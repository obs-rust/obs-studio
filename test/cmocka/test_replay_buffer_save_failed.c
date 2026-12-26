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
#include "obs-ffmpeg-mux.c.h"
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <setjmp.h>
#include <cmocka.h>

static const char *helper;
static signal_handler_t *signals;
static int saving, saved, wrote, warnings;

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
	return os_process_pipe_create(helper, type);
}

static void on_signal(void *data, calldata_t *cd)
{
	(void)cd;
	++*(int *)data;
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

/* Saves three packets with a helper that ends with the given command. */
static void save(struct ffmpeg_muxer *stream, const char *command)
{
	helper = command;
	saving = saved = wrote = warnings = 0;
	for (int i = 0; i < 3; i++) {
		long *refs = bmalloc(sizeof(long) + 1);
		*refs = 1;
		struct encoder_packet packet = {.data = (uint8_t *)(refs + 1),
						.size = 1,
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

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(test_completed_replay_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_helper_error_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_killed_helper_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_next_replay_is_saved, setup, teardown),
	};
	return cmocka_run_group_tests_name("replay_buffer_save_failed", tests, NULL, NULL);
}
