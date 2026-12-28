/* Saving a replay when the obs-ffmpeg-mux helper fails (#7979).
 *
 * The replay buffer writes the packets to the helper's pipe, and the helper
 * completes the file after the last one. If that fails (a full disk), only
 * the helper's exit code tells. replay_buffer_mux_thread() ignored it: the
 * log said "Wrote replay buffer to ..." and the output signalled "saved", on
 * which the frontend tells the user where the replay is.
 *
 * obs-ffmpeg-mux.c is built into the test, with a shell command as the
 * helper: it reads everything it is sent and then ends as the case wants.
 * The pipe and the exit code are the real ones. No display or OBS core is
 * needed.
 */
#include <pthread.h>
#include <stdbool.h>

/* Lets one case fail the start of the mux thread. */
static bool no_thread;
static int start_thread(pthread_t *thread, const pthread_attr_t *attr, void *(*start)(void *), void *arg)
{
	return no_thread ? 11 : pthread_create(thread, attr, start, arg);
}
#define pthread_create start_thread
#include "obs-ffmpeg-mux.c.h"
#undef pthread_create
#include <signal.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <setjmp.h>
#include <cmocka.h>

static const char *helper;
static signal_handler_t *signals;
static proc_handler_t *procs;
static int saving, saved, wrote, warnings;
static int save_failed;
static char failed_path[512];
static size_t packet_size = 1;

const char *obs_module_text(const char *key)
{
	return key;
}

obs_data_t *obs_output_get_settings(const obs_output_t *output)
{
	(void)output;
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "directory", "/tmp");
	obs_data_set_string(settings, "format", "replay-test");
	obs_data_set_string(settings, "extension", "mkv");
	return settings;
}

const char *obs_output_get_name(const obs_output_t *output)
{
	(void)output;
	return "replay";
}

signal_handler_t *obs_output_get_signal_handler(const obs_output_t *output)
{
	(void)output;
	return signals;
}

proc_handler_t *obs_output_get_proc_handler(const obs_output_t *output)
{
	(void)output;
	return procs;
}

obs_encoder_t *obs_output_get_video_encoder(const obs_output_t *output)
{
	(void)output;
	return NULL;
}

obs_encoder_t *obs_output_get_audio_encoder(const obs_output_t *output, size_t idx)
{
	(void)output;
	(void)idx;
	return NULL;
}

bool obs_encoder_get_extra_data(const obs_encoder_t *encoder, uint8_t **data, size_t *size)
{
	(void)encoder;
	static uint8_t header = 255;
	*data = &header;
	*size = 1;
	return true;
}

os_process_pipe_t *os_process_pipe_create2(const os_process_args_t *args, const char *type)
{
	(void)args;
	return helper ? os_process_pipe_create(helper, type) : NULL;
}

static void on_signal(void *data, calldata_t *cd)
{
	(void)cd;
	++*(int *)data;
}

static void on_save_failed(void *data, calldata_t *cd)
{
	(void)data;
	const char *path = calldata_string(cd, "path");
	assert_non_null(path);
	snprintf(failed_path, sizeof(failed_path), "%s", path);
	++save_failed;
}

static void on_log(int level, const char *format, va_list args, void *data)
{
	(void)data;
	char line[1024];
	vsnprintf(line, sizeof(line), format, args);
	if (strstr(line, "Wrote replay buffer to '/tmp/replay-test.mkv'"))
		++wrote;
	if (level == LOG_WARNING && strstr(line, "/tmp/replay-test.mkv"))
		++warnings;
}

static void begin_save(struct ffmpeg_muxer *stream, const char *command)
{
	helper = command;
	saving = saved = wrote = warnings = save_failed = 0;
	failed_path[0] = 0;
	for (int i = 0; i < 3; i++) {
		long *refs = bzalloc(sizeof(long) + packet_size);
		*refs = 1;
		struct encoder_packet packet = {.data = (uint8_t *)(refs + 1),
						.size = packet_size,
						.type = OBS_ENCODER_VIDEO,
						.pts = i,
						.dts = i,
						.dts_usec = i,
						.timebase_den = 1,
						.keyframe = i == 0};
		*packet.data = (uint8_t)i;
		deque_push_back(&stream->packets, &packet, sizeof(packet));
	}
	replay_buffer_save(stream);
}

/* Saves three packets with a helper that ends with the given command. */
static void save(struct ffmpeg_muxer *stream, const char *command)
{
	begin_save(stream, command);
	assert_true(stream->mux_thread_joinable);
	pthread_join(stream->mux_thread, NULL);
	stream->mux_thread_joinable = false;

	assert_int_equal(saving, 1);
	assert_false(os_atomic_load_bool(&stream->muxing));
	assert_null(stream->pipe);
	assert_int_equal(stream->mux_packets.num, 0);
	replay_buffer_clear(stream);
}

static int setup(void **state)
{
	signals = signal_handler_create();
	signal_handler_add(signals, "void saving(ptr output)");
	signal_handler_add(signals, "void saved()");
	signal_handler_connect(signals, "saving", on_signal, &saving);
	signal_handler_connect(signals, "saved", on_signal, &saved);
	signal_handler_add(signals, "void save_failed(string path)");
	signal_handler_connect(signals, "save_failed", on_save_failed, NULL);
	packet_size = 1;
	no_thread = false;
#ifndef _WIN32
	/* As in OBS: a helper that is gone gives a write error. */
	signal(SIGPIPE, SIG_IGN);
#endif
	base_set_log_handler(on_log, NULL);
	*state = bzalloc(sizeof(struct ffmpeg_muxer));
	return 0;
}

static int teardown(void **state)
{
	ffmpeg_mux_destroy(*state);
	base_set_log_handler(NULL, NULL);
	signal_handler_destroy(signals);
	return 0;
}

static void test_completed_replay_is_saved(void **state)
{
	save(*state, "cat >/dev/null");
	assert_int_equal(saved, 1);
	assert_int_equal(wrote, 1);
	assert_int_equal(warnings, 0);
}

static void expect_not_saved(void)
{
	assert_int_equal(saved, 0);
	assert_int_equal(wrote, 0);
	assert_int_equal(warnings, 1);
}

static void test_helper_error_is_not_saved(void **state)
{
	/* FFM_ERROR */
	save(*state, "cat >/dev/null; exit 255");
	expect_not_saved();
}

static void test_killed_helper_is_not_saved(void **state)
{
	save(*state, "cat >/dev/null; kill -9 $$");
	expect_not_saved();
}

/* A replay that failed does not stop the next one. */
static void test_next_replay_is_saved(void **state)
{
	save(*state, "cat >/dev/null; exit 255");
	expect_not_saved();
	save(*state, "cat >/dev/null");
	assert_int_equal(saved, 1);
	assert_int_equal(wrote, 1);
	assert_int_equal(warnings, 0);
}

/* Each failure is reported once (#8015), and the next replay is saved. */
static void expect_reported(struct ffmpeg_muxer *stream, const char *path)
{
	assert_int_equal(saved, 0);
	assert_int_equal(wrote, 0);
	assert_int_equal(save_failed, 1);
	assert_string_equal(failed_path, path);

	packet_size = 1;
	no_thread = false;
	save(stream, "cat >/dev/null");
	assert_int_equal(saved, 1);
	assert_int_equal(wrote, 1);
	assert_int_equal(save_failed, 0);
}

static void test_helper_error_is_reported(void **state)
{
	save(*state, "cat >/dev/null; exit 255");
	expect_reported(*state, "/tmp/replay-test.mkv");
}

static void test_helper_that_does_not_start_is_reported(void **state)
{
	save(*state, NULL);
	expect_reported(*state, "/tmp/replay-test.mkv");
}

/* The helper ends without an error and without reading: only the write fails.
 * The packets are larger than the pipe, so they cannot all fit into it. */
static void test_failed_write_is_reported(void **state)
{
	packet_size = 4 * 1024 * 1024;
	save(*state, "exit 0");
	expect_reported(*state, "/tmp/replay-test.mkv");
}

/* There is no file name yet. The packets must not end up in the next replay. */
static void test_thread_that_does_not_start_is_reported(void **state)
{
	struct ffmpeg_muxer *stream = *state;
	no_thread = true;
	begin_save(stream, "cat >/dev/null");
	assert_false(stream->mux_thread_joinable);
	assert_false(os_atomic_load_bool(&stream->muxing));
	assert_int_equal(stream->mux_packets.num, 0);
	replay_buffer_clear(stream);
	expect_reported(stream, "");
}

static void test_output_has_the_signal(void **state)
{
	(void)state;
	signal_handler_t *fixture = signals;
	signals = signal_handler_create();
	procs = proc_handler_create();
	struct ffmpeg_muxer *stream = replay_buffer_create(NULL, NULL);
	const bool missing = signal_handler_add(signals, "void save_failed(string path)");
	ffmpeg_mux_destroy(stream);
	proc_handler_destroy(procs);
	procs = NULL;
	signal_handler_destroy(signals);
	signals = fixture;
	assert_false(missing);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(test_completed_replay_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_helper_error_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_killed_helper_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_next_replay_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_helper_error_is_reported, setup, teardown),
		cmocka_unit_test_setup_teardown(test_helper_that_does_not_start_is_reported, setup, teardown),
		cmocka_unit_test_setup_teardown(test_failed_write_is_reported, setup, teardown),
		cmocka_unit_test_setup_teardown(test_thread_that_does_not_start_is_reported, setup, teardown),
		cmocka_unit_test_setup_teardown(test_output_has_the_signal, setup, teardown),
	};
	return cmocka_run_group_tests_name("replay_buffer_save_failed", tests, NULL, NULL);
}
