/* Direct actual-library characterization of
 * obs_output_can_begin_data_capture() before its extraction and Rust port
 * (Refs #6231). Preserve these assertions unchanged through the later Rust
 * swap.
 *
 * It pins what the public entry itself decides: the NULL diagnostic, that
 * the flags argument is ignored, that an active delay answers true and an
 * active output false without joining the end-capture thread, that
 * otherwise a running end-capture thread is joined before the check, and
 * which video, audio, encoders and service the output's own flags need.
 *
 * The check only asks whether each pointer is set, so the cases plant
 * stand-in pointers in the output and put the originals back before the
 * output is released; nothing dereferences them.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without
 * one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"

#define OUTPUT_ID "test_can_begin_output"
#define AV_FLAGS (OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO)

static bool obs_up;

/* Stand-ins for the pointers the check looks at: never dereferenced. */
static char stand_in[5];
#define FAKE_VIDEO_ENCODER ((obs_encoder_t *)&stand_in[0])
#define FAKE_AUDIO_ENCODER ((obs_encoder_t *)&stand_in[1])
#define FAKE_SERVICE ((obs_service_t *)&stand_in[2])
#define FAKE_VIDEO ((video_t *)&stand_in[3])
#define FAKE_AUDIO ((audio_t *)&stand_in[4])

static const char *output_name(void *type_data)
{
	(void)type_data;
	return "can begin output";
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
	return true;
}

static void output_stop(void *data, uint64_t ts)
{
	(void)data;
	(void)ts;
}

static void output_encoded_packet(void *data, struct encoder_packet *packet)
{
	(void)data;
	(void)packet;
}

/* Keep warnings and errors only, and every message while a case captures. */
struct captured_log {
	unsigned calls;
	int level;
	char message[256];
};
static struct captured_log *capture;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (capture) {
		capture->calls++;
		capture->level = lvl;
		vsnprintf(capture->message, sizeof(capture->message), msg, args);
		return;
	}
	if (lvl > LOG_WARNING)
		return;
	vfprintf(stderr, msg, args);
	fprintf(stderr, "\n");
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_output_info info = {
		.id = OUTPUT_ID,
		/* Encoded, so creating it needs no core video. */
		.flags = AV_FLAGS,
		.get_name = output_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_encoded_packet,
	};
	obs_register_output(&info);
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

/* What a case may change, put back before the output is released. */
struct fixture {
	obs_output_t *output;
	uint32_t flags;
	video_t *video;
	audio_t *audio;
	bool thread_started;
};

static struct fixture fixture;

static int setup(void **state)
{
	if (!obs_up)
		return 0;
	memset(&fixture, 0, sizeof(fixture));
	fixture.output = obs_output_create(OUTPUT_ID, "can-begin", NULL, NULL);
	assert_non_null(fixture.output);
	fixture.flags = fixture.output->info.flags;
	fixture.video = fixture.output->video;
	fixture.audio = fixture.output->audio;
	*state = fixture.output;
	return 0;
}

static int teardown(void **state)
{
	obs_output_t *output = *state;
	if (!output)
		return 0;
	if (os_atomic_exchange_bool(&output->end_data_capture_thread_joinable, false))
		pthread_join(output->end_data_capture_thread, NULL);
	os_atomic_set_bool(&output->delay_active, false);
	os_atomic_set_bool(&output->active, false);
	output->info.flags = fixture.flags;
	output->video = fixture.video;
	output->audio = fixture.audio;
	output->service = NULL;
	memset(output->video_encoders, 0, sizeof(output->video_encoders));
	memset(output->audio_encoders, 0, sizeof(output->audio_encoders));
	obs_output_release(output);
	*state = NULL;
	return 0;
}

/* The same answer for every flags argument. */
static bool can_begin(obs_output_t *output)
{
	bool result = obs_output_can_begin_data_capture(output, 0);
	assert_int_equal(obs_output_can_begin_data_capture(output, OBS_OUTPUT_VIDEO), result);
	assert_int_equal(obs_output_can_begin_data_capture(output, UINT32_MAX), result);
	return result;
}

/* A stand-in end-capture thread that finishes only after a delay, so a
 * caller that returns after it set `done` must have joined it. */
static volatile bool end_thread_done;

static void *slow_end_thread(void *data)
{
	(void)data;
	os_sleep_ms(100);
	os_atomic_set_bool(&end_thread_done, true);
	return NULL;
}

static void start_end_thread(obs_output_t *output)
{
	os_atomic_set_bool(&end_thread_done, false);
	assert_int_equal(pthread_create(&output->end_data_capture_thread, NULL, slow_end_thread, NULL), 0);
	os_atomic_set_bool(&output->end_data_capture_thread_joinable, true);
}

static void null_output_diagnostic(void **state)
{
	(void)state;
	struct captured_log log = {0};
	capture = &log;
	bool result = obs_output_can_begin_data_capture(NULL, 0);
	capture = NULL;
	assert_false(result);
	assert_int_equal(log.calls, 1);
	assert_int_equal(log.level, LOG_DEBUG);
	assert_string_equal(log.message, "obs_output_can_begin_data_capture: Null 'output' parameter");
}

/* An encoded audio/video output needs a video and an audio encoder, at any
 * index. */
static void encoded_needs_both_encoders(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;

	assert_false(can_begin(output));

	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	assert_false(can_begin(output));

	output->video_encoders[0] = NULL;
	output->audio_encoders[0] = FAKE_AUDIO_ENCODER;
	assert_false(can_begin(output));

	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	assert_true(can_begin(output));

	/* Not only the first slot counts. */
	output->video_encoders[0] = NULL;
	output->audio_encoders[0] = NULL;
	output->video_encoders[MAX_OUTPUT_VIDEO_ENCODERS - 1] = FAKE_VIDEO_ENCODER;
	output->audio_encoders[MAX_OUTPUT_AUDIO_ENCODERS - 1] = FAKE_AUDIO_ENCODER;
	assert_true(can_begin(output));

	/* An encoded output ignores its video and audio. */
	output->video_encoders[MAX_OUTPUT_VIDEO_ENCODERS - 1] = NULL;
	output->video = FAKE_VIDEO;
	output->audio = FAKE_AUDIO;
	assert_false(can_begin(output));
}

/* What the output's flags ask for is what it needs. */
static void flags_choose_what_is_needed(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;

	output->info.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_VIDEO;
	assert_false(can_begin(output));
	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	assert_true(can_begin(output));

	output->info.flags = OBS_OUTPUT_ENCODED | OBS_OUTPUT_AUDIO;
	assert_false(can_begin(output));
	output->audio_encoders[0] = FAKE_AUDIO_ENCODER;
	assert_true(can_begin(output));

	output->info.flags = AV_FLAGS | OBS_OUTPUT_SERVICE;
	assert_false(can_begin(output));
	output->service = FAKE_SERVICE;
	assert_true(can_begin(output));

	/* Nothing asked for: nothing needed. */
	memset(output->video_encoders, 0, sizeof(output->video_encoders));
	memset(output->audio_encoders, 0, sizeof(output->audio_encoders));
	output->service = NULL;
	output->info.flags = 0;
	assert_true(can_begin(output));
	output->info.flags = OBS_OUTPUT_ENCODED;
	assert_true(can_begin(output));
}

/* A raw output needs its video and audio, and ignores encoders. */
static void raw_needs_video_and_audio(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	output->info.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO;
	output->video = NULL;
	output->audio = NULL;
	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	output->audio_encoders[0] = FAKE_AUDIO_ENCODER;
	assert_false(can_begin(output));

	output->video = FAKE_VIDEO;
	assert_false(can_begin(output));

	output->video = NULL;
	output->audio = FAKE_AUDIO;
	assert_false(can_begin(output));

	output->video = FAKE_VIDEO;
	assert_true(can_begin(output));
}

/* An active delay answers true whatever the output has or is, and joins
 * nothing. */
static void active_delay_is_ready_without_join(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	os_atomic_set_bool(&output->delay_active, true);
	assert_true(can_begin(output));

	os_atomic_set_bool(&output->active, true);
	start_end_thread(output);
	assert_true(can_begin(output));
	assert_true(os_atomic_load_bool(&output->end_data_capture_thread_joinable));
}

/* An active output answers false even when it has everything, and joins
 * nothing. */
static void active_output_refuses_without_join(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;
	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	output->audio_encoders[0] = FAKE_AUDIO_ENCODER;
	assert_true(can_begin(output));

	os_atomic_set_bool(&output->active, true);
	start_end_thread(output);
	assert_false(can_begin(output));
	assert_true(os_atomic_load_bool(&output->end_data_capture_thread_joinable));
}

/* Otherwise an end-capture thread still running is joined first, whether
 * the answer is then true or false. */
static void joins_end_thread_before_check(void **state)
{
	if (!obs_up)
		skip();
	obs_output_t *output = *state;

	start_end_thread(output);
	assert_false(obs_output_can_begin_data_capture(output, 0));
	assert_true(os_atomic_load_bool(&end_thread_done));
	assert_false(os_atomic_load_bool(&output->end_data_capture_thread_joinable));

	output->video_encoders[0] = FAKE_VIDEO_ENCODER;
	output->audio_encoders[0] = FAKE_AUDIO_ENCODER;
	start_end_thread(output);
	assert_true(obs_output_can_begin_data_capture(output, 0));
	assert_true(os_atomic_load_bool(&end_thread_done));
	assert_false(os_atomic_load_bool(&output->end_data_capture_thread_joinable));

	/* Nothing left to join: it answers again without one. */
	assert_true(obs_output_can_begin_data_capture(output, 0));
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_output_diagnostic),
		cmocka_unit_test_setup_teardown(encoded_needs_both_encoders, setup, teardown),
		cmocka_unit_test_setup_teardown(flags_choose_what_is_needed, setup, teardown),
		cmocka_unit_test_setup_teardown(raw_needs_video_and_audio, setup, teardown),
		cmocka_unit_test_setup_teardown(active_delay_is_ready_without_join, setup, teardown),
		cmocka_unit_test_setup_teardown(active_output_refuses_without_join, setup, teardown),
		cmocka_unit_test_setup_teardown(joins_end_thread_before_check, setup, teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
