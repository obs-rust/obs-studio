/* Saving a replay through the output's callbacks (#7979, #8028).
 *
 * The replay buffer writes the packets to the helper's pipe, and the helper
 * completes the file after the last one. If that fails (a full disk), only
 * the helper's exit code tells. The output ignored it: the log said "Wrote
 * replay buffer to ..." and it signalled "saved", on which the frontend tells
 * the user where the replay is.
 *
 * The test drives the output as libobs does: its callbacks, its "save"
 * procedure and its signals. A shell command is the helper: it reads
 * everything it is sent and then ends as the case wants. The pipe and the exit
 * code are the real ones. No display or OBS core is needed.
 */
#include <signal.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <setjmp.h>
#include <unistd.h>
#include <cmocka.h>
#include <obs-module.h>
#include <util/pipe.h>
#include <util/platform.h>
#include <util/threading.h>
#include "plugins/obs-ffmpeg/ffmpeg-mux/ffmpeg-mux.h"

extern struct obs_output_info replay_buffer;

static const char *helper;
static signal_handler_t *signals;
static proc_handler_t *procs;
static volatile long saving, saved, wrote, warnings;
static long long max_size_mb;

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
	obs_data_set_int(settings, "max_time_sec", 20);
	obs_data_set_int(settings, "max_size_mb", max_size_mb);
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

proc_handler_t *obs_output_get_proc_handler(const obs_output_t *output)
{
	(void)output;
	return procs;
}

bool obs_output_can_begin_data_capture(const obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

bool obs_output_initialize_encoders(obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

bool obs_output_begin_data_capture(obs_output_t *output, uint32_t flags)
{
	(void)output;
	(void)flags;
	return true;
}

static void on_signal(void *data, calldata_t *cd)
{
	(void)cd;
	os_atomic_inc_long(data);
}

static void on_log(int level, const char *format, va_list args, void *data)
{
	(void)data;
	char line[1024];
	vsnprintf(line, sizeof(line), format, args);
	if (strstr(line, "Wrote replay buffer to '/tmp/replay-test.mkv'"))
		os_atomic_inc_long(&wrote);
	if (level == LOG_WARNING && strstr(line, "/tmp/replay-test.mkv"))
		os_atomic_inc_long(&warnings);
}

/* The callback borrows the packet, as libobs lends it. */
static void deliver(void *output, size_t size, int64_t dts, bool keyframe, bool last)
{
	long *refs = bzalloc(sizeof(long) + size);
	*refs = 1;
	struct encoder_packet packet = {.data = (uint8_t *)(refs + 1),
					.size = size,
					.type = OBS_ENCODER_VIDEO,
					.pts = dts,
					.dts = dts,
					.dts_usec = dts,
					.sys_dts_usec = last ? INT64_MAX : 0,
					.timebase_num = 1,
					.timebase_den = 1000000,
					.keyframe = keyframe};
	*packet.data = (uint8_t)dts;
	replay_buffer.encoded_packet(output, &packet);
	obs_encoder_packet_release(&packet);
}

/* get_last_replay has no path while a replay is written. */
static bool writing(void)
{
	calldata_t cd = {0};
	assert_true(proc_handler_call(procs, "get_last_replay", &cd));
	const bool writing = calldata_string(&cd, "path") == NULL;
	calldata_free(&cd);
	return writing;
}

/* Asks for a save, which the next packet starts, and waits for its end. */
static void save_with(void *output, const char *command, size_t size, int64_t dts, bool keyframe)
{
	helper = command;
	os_atomic_set_long(&saving, 0);
	os_atomic_set_long(&saved, 0);
	os_atomic_set_long(&wrote, 0);
	os_atomic_set_long(&warnings, 0);

	calldata_t cd = {0};
	assert_true(proc_handler_call(procs, "save", &cd));
	calldata_free(&cd);
	deliver(output, size, dts, keyframe, true);
	assert_int_equal(saving, 1);

	/* "saved" comes last, after the log line and the end of the writing. */
	for (int i = 0; i < 3000 && (writing() || (os_atomic_load_long(&wrote) && !os_atomic_load_long(&saved))); i++)
		os_sleep_ms(10);
	assert_false(writing());
}

/* Saves three packets with a helper that ends with the given command. */
static void save(void *output, const char *command)
{
	assert_true(replay_buffer.start(output));
	deliver(output, 1, 0, true, false);
	deliver(output, 1, 1, false, false);
	save_with(output, command, 1, 2, false);
}

static long allocations;

static int setup(void **state)
{
	allocations = bnum_allocs();
	max_size_mb = 0;
	signals = signal_handler_create();
	procs = proc_handler_create();
	*state = replay_buffer.create(NULL, NULL);
	signal_handler_connect(signals, "saving", on_signal, (void *)&saving);
	signal_handler_connect(signals, "saved", on_signal, (void *)&saved);
	base_set_log_handler(on_log, NULL);
	return 0;
}

static int teardown(void **state)
{
	/* Joins the thread that writes, so a late "saved" counts too. */
	const long before = saved;
	replay_buffer.destroy(*state);
	base_set_log_handler(NULL, NULL);
	proc_handler_destroy(procs);
	signal_handler_destroy(signals);
	/* Every packet, the snapshots and the pipes are gone. */
	return saved == before && bnum_allocs() == allocations ? 0 : -1;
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

/* The replay buffer never returned from a packet that was past its limit on
 * its own (#8028). It keeps the packet with the group it belongs to, so the
 * file starts with a keyframe. */
static void test_packet_above_the_limit_keeps_its_group(void **state)
{
#ifndef OBS_MUX_WRITER_RUST
	(void)state;
	skip(); /* the original C hangs */
#else
	char path[] = "/tmp/replay-pipe-XXXXXX";
	const int fd = mkstemp(path);
	assert_true(fd >= 0);
	char command[64];
	snprintf(command, sizeof(command), "cat >%s", path);

	alarm(30);
	max_size_mb = 1;
	assert_true(replay_buffer.start(*state));
	for (int i = 0; i < 6; i++)
		deliver(*state, 1, i, i % 2 == 0, false);
	save_with(*state, command, 1024 * 1024 + 1, 6, false);
	alarm(0);
	assert_int_equal(saved, 1);

	/* The codec header, the last keyframe, its frame and the new one. */
	const uint32_t sizes[] = {1, 1, 1, 1024 * 1024 + 1};
	FILE *pipe = fdopen(fd, "rb");
	struct ffm_packet_info info;
	for (size_t i = 0; i < 4; i++) {
		assert_int_equal(fread(&info, sizeof(info), 1, pipe), 1);
		assert_int_equal(info.size, sizes[i]);
		assert_int_equal(info.type, FFM_PACKET_VIDEO);
		assert_int_equal(info.keyframe, i == 1);
		if (i)
			assert_int_equal(info.dts, i - 1);
		assert_int_equal(fseek(pipe, (long)info.size, SEEK_CUR), 0);
	}
	assert_int_equal(fread(&info, 1, 1, pipe), 0);
	fclose(pipe);
	unlink(path);
#endif
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(test_completed_replay_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_helper_error_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_killed_helper_is_not_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_next_replay_is_saved, setup, teardown),
		cmocka_unit_test_setup_teardown(test_packet_above_the_limit_keeps_its_group, setup, teardown),
	};
	return cmocka_run_group_tests_name("replay_buffer_save", tests, NULL, NULL);
}
