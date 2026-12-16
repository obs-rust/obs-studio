/* Direct actual-library characterization of obs_output_pause() before its
 * extraction and Rust port (Refs #6236). Preserve these assertions
 * unchanged through the later Rust swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic, the
 * OBS_OUTPUT_CAN_PAUSE and active gates, the quiet success when the output
 * is already in the wanted state, the route to the encoders (encoded
 * output) or to the output's own pause record (raw output), and on success
 * the paused store, the "pause" / "unpause" signal and the LOG_INFO line.
 * An encoded pause is all or nothing: one encoder whose record refuses
 * leaves every encoder as it was. test_output_pause_steps covers the pause
 * plan's helpers on stand-in records; here they run inside the library.
 *
 * The pause time is read on the core video frame grid, so the cases reset
 * core video (libobs-opengl, 30 fps). The outputs are never started: a case
 * marks one active by hand and puts it back before it is released, so no
 * frame or packet reaches the pause records while a case reads them.
 *
 * Core video needs a graphics module and libobs needs an X display on
 * Linux, so the cases skip without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define RAW_ID "test_pause_raw_output"
#define ENCODED_ID "test_pause_encoded_output"
#define FIXED_ID "test_pause_fixed_output"
#define VENC_ID "test_pause_video_encoder"
#define AENC_ID "test_pause_audio_encoder"

/* 30 fps: the frame interval the pause times snap to. */
#define FRAME_INTERVAL_NS 33333333ULL

static bool obs_up;

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "pause output";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	(void)data;
	return false;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_raw_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

static const char *enc_name(void *type_data)
{
	(void)type_data;
	return "pause encoder";
}

static void *enc_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	return encoder;
}

static void enc_destroy(void *data)
{
	(void)data;
}

static bool enc_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	(void)data;
	(void)frame;
	(void)packet;
	*received = false;
	return true;
}

static size_t aenc_frame_size(void *data)
{
	(void)data;
	return 1024;
}

/* While a case captures, keep the messages obs_output_pause() writes: its
 * NULL diagnostic and its "output <name> ..." line. Other threads' messages
 * are left out. Outside a capture, print warnings and errors only. */
struct captured_log {
	unsigned calls;
	int level;
	char message[256];
};
/* Guards the log selector: the test thread sets it, the thread that
 * logs reads it. */
static pthread_mutex_t select_mutex = PTHREAD_MUTEX_INITIALIZER;
static struct captured_log *capture;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	char text[256];
	vsnprintf(text, sizeof(text), msg, args);
	pthread_mutex_lock(&select_mutex);
	if (capture && (strncmp(text, "output pause-", 13) == 0 || strncmp(text, "obs_output_pause", 16) == 0)) {
		capture->calls++;
		capture->level = lvl;
		snprintf(capture->message, sizeof(capture->message), "%s", text);
		pthread_mutex_unlock(&select_mutex);
		return;
	}
	pthread_mutex_unlock(&select_mutex);
	if (lvl > LOG_WARNING)
		return;
	fprintf(stderr, "%s\n", text);
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.adapter = 0,
		.gpu_conversion = false,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed\n");
		obs_shutdown();
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
		obs_shutdown();
		return 0;
	}

	struct obs_output_info raw = {
		.id = RAW_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_CAN_PAUSE,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.raw_video = output_raw_video,
	};
	obs_register_output(&raw);

	struct obs_output_info encoded = {
		.id = ENCODED_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED | OBS_OUTPUT_CAN_PAUSE,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&encoded);

	struct obs_output_info fixed = encoded;
	fixed.id = FIXED_ID;
	fixed.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED;
	obs_register_output(&fixed);

	struct obs_encoder_info venc = {
		.id = VENC_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = enc_encode,
	};
	obs_register_encoder(&venc);

	struct obs_encoder_info aenc = {
		.id = AENC_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = enc_name,
		.create = enc_create,
		.destroy = enc_destroy,
		.encode = enc_encode,
		.get_frame_size = aenc_frame_size,
	};
	obs_register_encoder(&aenc);

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

/* The signals a case saw, with the output each one named. */
struct signals {
	unsigned pause;
	unsigned unpause;
	obs_output_t *last_output;
};

struct fixture {
	obs_output_t *output;
	obs_encoder_t *venc;
	obs_encoder_t *aenc;
	struct signals signals;
};

static struct fixture fixture;

static void on_pause(void *data, calldata_t *cd)
{
	struct signals *s = data;
	s->pause++;
	s->last_output = calldata_ptr(cd, "output");
}

static void on_unpause(void *data, calldata_t *cd)
{
	struct signals *s = data;
	s->unpause++;
	s->last_output = calldata_ptr(cd, "output");
}

static void make_output(const char *id, const char *name, bool encoders)
{
	memset(&fixture, 0, sizeof(fixture));
	fixture.output = obs_output_create(id, name, NULL, NULL);
	assert_non_null(fixture.output);
	signal_handler_t *sh = obs_output_get_signal_handler(fixture.output);
	signal_handler_connect(sh, "pause", on_pause, &fixture.signals);
	signal_handler_connect(sh, "unpause", on_unpause, &fixture.signals);
	if (encoders) {
		fixture.venc = obs_video_encoder_create(VENC_ID, "pause-venc", NULL, NULL);
		fixture.aenc = obs_audio_encoder_create(AENC_ID, "pause-aenc", NULL, 0, NULL);
		assert_non_null(fixture.venc);
		assert_non_null(fixture.aenc);
	}
}

static int setup_raw(void **state)
{
	if (!obs_up)
		return 0;
	make_output(RAW_ID, "pause-raw", false);
	*state = fixture.output;
	return 0;
}

static int setup_encoded(void **state)
{
	if (!obs_up)
		return 0;
	make_output(ENCODED_ID, "pause-enc", true);
	*state = fixture.output;
	return 0;
}

static int setup_fixed(void **state)
{
	if (!obs_up)
		return 0;
	make_output(FIXED_ID, "pause-fixed", false);
	*state = fixture.output;
	return 0;
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	signal_handler_t *sh = obs_output_get_signal_handler(output);
	signal_handler_disconnect(sh, "pause", on_pause, &fixture.signals);
	signal_handler_disconnect(sh, "unpause", on_unpause, &fixture.signals);
	os_atomic_set_bool(&output->active, false);
	os_atomic_set_bool(&output->paused, false);
	obs_output_release(output);
	obs_encoder_release(fixture.venc);
	obs_encoder_release(fixture.aenc);
	memset(&fixture, 0, sizeof(fixture));
	*state = NULL;
	return 0;
}

static void set_encoders(obs_output_t *output, bool video, bool audio)
{
	if (video)
		obs_output_set_video_encoder(output, fixture.venc);
	if (audio)
		obs_output_set_audio_encoder(output, fixture.aenc, 0);
}

/* obs_output_pause() under capture: the answer, with the log it wrote. */
static bool pause_logged(obs_output_t *output, bool pause, struct captured_log *log)
{
	memset(log, 0, sizeof(*log));
	pthread_mutex_lock(&select_mutex);
	capture = log;
	pthread_mutex_unlock(&select_mutex);
	bool result = obs_output_pause(output, pause);
	pthread_mutex_lock(&select_mutex);
	capture = NULL;
	pthread_mutex_unlock(&select_mutex);
	return result;
}

static void assert_quiet(const struct captured_log *log)
{
	assert_int_equal(log->calls, 0);
	assert_int_equal(fixture.signals.pause, 0);
	assert_int_equal(fixture.signals.unpause, 0);
}

static void assert_record_untouched(const struct pause_data *pause)
{
	assert_true(pause->ts_start == 0);
	assert_true(pause->ts_end == 0);
	assert_true(pause->ts_offset == 0);
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log;
	assert_false(pause_logged(NULL, true, &log));
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_pause: Null 'output' parameter");

	assert_false(pause_logged(NULL, false, &log));
	assert_int_equal(log.calls, 1);
	assert_string_equal(log.message, "obs_output_pause: Null 'output' parameter");
}

/* An output whose flags lack OBS_OUTPUT_CAN_PAUSE refuses either way, even
 * while active and even when it is already in the wanted state. */
static void needs_can_pause_flag(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	os_atomic_set_bool(&output->active, true);

	assert_false(pause_logged(output, true, &log));
	assert_false(pause_logged(output, false, &log));
	assert_false(obs_output_paused(output));
	assert_quiet(&log);
}

/* An output that can pause refuses while inactive, even when it is already
 * in the wanted state; nothing is stored. */
static void inactive_output_refuses(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;

	assert_false(pause_logged(output, true, &log));
	assert_false(pause_logged(output, false, &log));
	assert_false(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&output->pause);

	os_atomic_set_bool(&output->paused, true);
	assert_false(pause_logged(output, true, &log));
	assert_false(pause_logged(output, false, &log));
	assert_true(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&output->pause);
}

/* Already in the wanted state: true at once, with no signal, no log and no
 * change to the pause record. */
static void already_in_that_state_succeeds_quietly(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	os_atomic_set_bool(&output->active, true);

	assert_true(pause_logged(output, false, &log));
	assert_false(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&output->pause);

	os_atomic_set_bool(&output->paused, true);
	assert_true(pause_logged(output, true, &log));
	assert_true(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&output->pause);
}

/* A raw output pauses and unpauses on its own record, at times on the frame
 * grid, and signals and logs each change. */
static void raw_pause_and_unpause(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	os_atomic_set_bool(&output->active, true);

	uint64_t before = os_gettime_ns();
	assert_true(pause_logged(output, true, &log));
	assert_true(obs_output_paused(output));
	assert_int_equal(fixture.signals.pause, 1);
	assert_int_equal(fixture.signals.unpause, 0);
	assert_ptr_equal(fixture.signals.last_output, output);
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_INFO);
	assert_string_equal(log.message, "output pause-raw paused");

	uint64_t start = output->pause.ts_start;
	assert_true(start > before);
	assert_true(start % FRAME_INTERVAL_NS == 0);
	assert_true(output->pause.ts_end == 0);
	assert_true(output->pause.ts_offset == 0);

	assert_true(pause_logged(output, false, &log));
	assert_false(obs_output_paused(output));
	assert_int_equal(fixture.signals.pause, 1);
	assert_int_equal(fixture.signals.unpause, 1);
	assert_ptr_equal(fixture.signals.last_output, output);
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_INFO);
	assert_string_equal(log.message, "output pause-raw unpaused");

	assert_true(output->pause.ts_start == start);
	assert_true(output->pause.ts_end >= start);
	assert_true(output->pause.ts_end % FRAME_INTERVAL_NS == 0);
	assert_true(output->pause.ts_offset == output->pause.ts_end - start);
}

/* A raw record that refuses fails the call: nothing is stored, signalled or
 * logged. A record whose pause has ended can't start another until the
 * output's video resets it, and one never started can't stop. */
static void raw_record_refuses(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	os_atomic_set_bool(&output->active, true);

	output->pause.ts_end = 5;
	assert_false(pause_logged(output, true, &log));
	assert_false(obs_output_paused(output));
	assert_quiet(&log);
	assert_true(output->pause.ts_start == 0);
	assert_true(output->pause.ts_end == 5);

	output->pause.ts_end = 0;
	os_atomic_set_bool(&output->paused, true);
	assert_false(pause_logged(output, false, &log));
	assert_true(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&output->pause);
}

/* An encoded output pauses every encoder it has, at one time on the frame
 * grid, and not its own record. */
static void encoded_pause_and_unpause(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	set_encoders(output, true, true);
	os_atomic_set_bool(&output->active, true);

	uint64_t before = os_gettime_ns();
	assert_true(pause_logged(output, true, &log));
	assert_true(obs_output_paused(output));
	assert_true(obs_encoder_paused(fixture.venc));
	assert_true(obs_encoder_paused(fixture.aenc));
	assert_int_equal(fixture.signals.pause, 1);
	assert_ptr_equal(fixture.signals.last_output, output);
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_INFO);
	assert_string_equal(log.message, "output pause-enc paused");

	uint64_t start = fixture.venc->pause.ts_start;
	assert_true(start > before);
	assert_true(start % FRAME_INTERVAL_NS == 0);
	assert_true(fixture.aenc->pause.ts_start == start);
	assert_true(fixture.venc->pause.ts_end == 0);
	assert_true(fixture.aenc->pause.ts_end == 0);
	assert_record_untouched(&output->pause);

	assert_true(pause_logged(output, false, &log));
	assert_false(obs_output_paused(output));
	assert_false(obs_encoder_paused(fixture.venc));
	assert_false(obs_encoder_paused(fixture.aenc));
	assert_int_equal(fixture.signals.unpause, 1);
	assert_int_equal(log.calls, 1);
	assert_string_equal(log.message, "output pause-enc unpaused");

	uint64_t end = fixture.venc->pause.ts_end;
	assert_true(end >= start);
	assert_true(end % FRAME_INTERVAL_NS == 0);
	assert_true(fixture.aenc->pause.ts_end == end);
	assert_true(fixture.venc->pause.ts_offset == end - start);
	assert_true(fixture.aenc->pause.ts_offset == end - start);
	assert_record_untouched(&output->pause);
}

/* With no video encoder an encoded output has no frame grid to pause on:
 * it refuses and leaves its audio encoder alone. */
static void encoded_needs_video_encoder(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	set_encoders(output, false, true);
	os_atomic_set_bool(&output->active, true);

	assert_false(pause_logged(output, true, &log));
	assert_false(obs_output_paused(output));
	assert_false(obs_encoder_paused(fixture.aenc));
	assert_quiet(&log);
	assert_record_untouched(&fixture.aenc->pause);
}

/* One encoder whose record refuses fails the whole pause: no encoder is
 * paused or changed. Unpausing encoders that never started a pause fails the
 * same way, and the output stays paused. */
static void encoded_pause_is_all_or_nothing(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	struct captured_log log;
	set_encoders(output, true, true);
	os_atomic_set_bool(&output->active, true);

	fixture.aenc->pause.ts_end = 5;
	assert_false(pause_logged(output, true, &log));
	assert_false(obs_output_paused(output));
	assert_false(obs_encoder_paused(fixture.venc));
	assert_false(obs_encoder_paused(fixture.aenc));
	assert_quiet(&log);
	assert_record_untouched(&fixture.venc->pause);
	assert_true(fixture.aenc->pause.ts_start == 0);

	fixture.aenc->pause.ts_end = 0;
	os_atomic_set_bool(&output->paused, true);
	assert_false(pause_logged(output, false, &log));
	assert_true(obs_output_paused(output));
	assert_quiet(&log);
	assert_record_untouched(&fixture.venc->pause);
	assert_record_untouched(&fixture.aenc->pause);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(needs_can_pause_flag, setup_fixed, teardown),
		cmocka_unit_test_setup_teardown(inactive_output_refuses, setup_raw, teardown),
		cmocka_unit_test_setup_teardown(already_in_that_state_succeeds_quietly, setup_raw, teardown),
		cmocka_unit_test_setup_teardown(raw_pause_and_unpause, setup_raw, teardown),
		cmocka_unit_test_setup_teardown(raw_record_refuses, setup_raw, teardown),
		cmocka_unit_test_setup_teardown(encoded_pause_and_unpause, setup_encoded, teardown),
		cmocka_unit_test_setup_teardown(encoded_needs_video_encoder, setup_encoded, teardown),
		cmocka_unit_test_setup_teardown(encoded_pause_is_all_or_nothing, setup_encoded, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
