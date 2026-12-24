/* Direct actual-library characterization of obs_encoder_start() before its
 * extraction and Rust port (Refs #6282). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * obs_encoder_start() is not exported. The cases reach it the way outputs do:
 * obs_output_start() begins data capture, which starts each of the output's
 * encoders with the output's packet callback. obs_output_stop() stops them
 * again (obs_encoder_stop(), #6277).
 *
 * The video cases use a video encoder on a raw video_t that nobody feeds, so
 * no frame is ever encoded and the encoder's pts and packet times only change
 * where the start changes them. No core video is needed, so the cases run on
 * every platform:
 * - the first start, and again a start after the last stop: the callback is
 *   added; paused, the pause data, the packet times and the pts are reset;
 *   the encoder connects to its video_t and goes active.
 * - a second output on a running video encoder: its callback is added, the
 *   plugin is asked for one keyframe, and nothing is reset or reconnected.
 *   A plugin without request_keyframe is simply not asked.
 * - a second output on a running audio encoder (obs_get_audio()): its
 *   callback is added and the plugin is never asked for a keyframe.
 *
 * obs_startup() needs a display on Linux, so there the cases skip without one
 * (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "obs-internal.h"
#include "util/platform.h"
#include "util/threading.h"

#define AUDIO_OUTPUT_ID "test_encoder_start_audio_output"
#define VIDEO_OUTPUT_ID "test_encoder_start_video_output"
#define AUDIO_ENCODER_ID "test_encoder_start_audio"
#define VIDEO_ENCODER_ID "test_encoder_start_video"
#define PLAIN_VIDEO_ENCODER_ID "test_encoder_start_plain_video"
#define WAIT_MS 10000
#define POLL_MS 2
#define DIRTY_PTS 123456

static bool obs_up;
static video_t *video;

static volatile long create_calls;
static volatile long destroy_calls;
static volatile long keyframe_calls;
static void *volatile keyframe_data;

#if defined(__GNUC__) || defined(__clang__)
__attribute__((format(printf, 2, 0)))
#endif
static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl > LOG_WARNING)
		return;
	char text[512];
	vsnprintf(text, sizeof(text), msg, args);
	fprintf(stderr, "%s\n", text);
}

static const char *type_name(void *type_data)
{
	(void)type_data;
	return "encoder start test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	os_atomic_inc_long(&create_calls);
	return bzalloc(1);
}

static void encoder_destroy(void *data)
{
	os_atomic_inc_long(&destroy_calls);
	bfree(data);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	(void)frame;
	(void)pkt;
	*received = false;
	return true;
}

static size_t frame_size(void *data)
{
	(void)data;
	return 1024;
}

static void request_keyframe(void *data)
{
	keyframe_data = data;
	os_atomic_inc_long(&keyframe_calls);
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
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	if (!obs_output_initialize_encoders(output, 0))
		return false;
	return obs_output_begin_data_capture(output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture(data);
}

static void output_packet(void *data, struct encoder_packet *pkt)
{
	(void)data;
	(void)pkt;
}

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed (no display?): cases skip\n");
		return 0;
	}
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "obs_reset_audio failed: cases skip\n");
		obs_shutdown();
		return 0;
	}
	struct obs_output_info output = {
		.id = AUDIO_OUTPUT_ID,
		.flags = OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
		.get_name = type_name,
		.create = output_create,
		.destroy = output_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);
	output.id = VIDEO_OUTPUT_ID;
	output.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED;
	obs_register_output(&output);

	struct obs_encoder_info audio = {
		.id = AUDIO_ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
		.request_keyframe = request_keyframe,
	};
	obs_register_encoder(&audio);
	struct obs_encoder_info video_encoder = {
		.id = VIDEO_ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.request_keyframe = request_keyframe,
	};
	obs_register_encoder(&video_encoder);
	video_encoder.id = PLAIN_VIDEO_ENCODER_ID;
	video_encoder.request_keyframe = NULL;
	obs_register_encoder(&video_encoder);

	struct video_output_info voi = {
		.name = "encoder start video",
		.format = VIDEO_FORMAT_I420,
		.fps_num = 30,
		.fps_den = 1,
		.width = 64,
		.height = 64,
		.range = VIDEO_RANGE_PARTIAL,
		.colorspace = VIDEO_CS_709,
		.cache_size = 4,
	};
	if (video_output_open(&video, &voi) != VIDEO_OUTPUT_SUCCESS) {
		fprintf(stderr, "video_output_open failed: cases skip\n");
		obs_shutdown();
		return 0;
	}
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		/* Its thread reads the core for the profiler's name store: it
		 * ends before the core goes (#7654). */
		video_output_stop(video);
		obs_shutdown();
		video_output_close(video);
	}
	return 0;
}

static void reset_record(void)
{
	os_atomic_set_long(&create_calls, 0);
	os_atomic_set_long(&destroy_calls, 0);
	os_atomic_set_long(&keyframe_calls, 0);
	keyframe_data = NULL;
}

static size_t num_callbacks(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->callbacks_mutex);
	size_t num = encoder->callbacks.num;
	pthread_mutex_unlock(&encoder->callbacks_mutex);
	return num;
}

static bool has_callback_for(obs_encoder_t *encoder, obs_output_t *output)
{
	bool found = false;
	pthread_mutex_lock(&encoder->callbacks_mutex);
	for (size_t i = 0; i < encoder->callbacks.num; i++) {
		if (encoder->callbacks.array[i].param == output)
			found = true;
	}
	pthread_mutex_unlock(&encoder->callbacks_mutex);
	return found;
}

/* State the first start must reset. Only set on a stopped encoder, or on a
 * running one nobody feeds (see the file comment). */
static void dirty(obs_encoder_t *encoder)
{
	os_atomic_set_bool(&encoder->paused, true);
	pthread_mutex_lock(&encoder->pause.mutex);
	encoder->pause.last_video_ts = 11;
	encoder->pause.ts_start = 22;
	encoder->pause.ts_end = 33;
	encoder->pause.ts_offset = 44;
	pthread_mutex_unlock(&encoder->pause.mutex);
	struct encoder_packet_time *ept = da_push_back_new(encoder->encoder_packet_times);
	ept->pts = 1;
	ept = da_push_back_new(encoder->encoder_packet_times);
	ept->pts = 2;
	encoder->cur_pts = DIRTY_PTS;
}

static void assert_reset(obs_encoder_t *encoder)
{
	assert_false(os_atomic_load_bool(&encoder->paused));
	pthread_mutex_lock(&encoder->pause.mutex);
	assert_int_equal(encoder->pause.last_video_ts, 0);
	assert_int_equal(encoder->pause.ts_start, 0);
	assert_int_equal(encoder->pause.ts_end, 0);
	assert_int_equal(encoder->pause.ts_offset, 0);
	pthread_mutex_unlock(&encoder->pause.mutex);
	assert_int_equal(encoder->encoder_packet_times.num, 0);
	assert_int_equal(encoder->cur_pts, 0);
}

static void assert_dirty(obs_encoder_t *encoder)
{
	assert_true(os_atomic_load_bool(&encoder->paused));
	pthread_mutex_lock(&encoder->pause.mutex);
	assert_int_equal(encoder->pause.last_video_ts, 11);
	assert_int_equal(encoder->pause.ts_start, 22);
	assert_int_equal(encoder->pause.ts_end, 33);
	assert_int_equal(encoder->pause.ts_offset, 44);
	pthread_mutex_unlock(&encoder->pause.mutex);
	assert_int_equal(encoder->encoder_packet_times.num, 2);
	assert_int_equal(encoder->cur_pts, DIRTY_PTS);
}

static obs_encoder_t *create_audio_encoder(const char *name)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(AUDIO_ENCODER_ID, name, NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	return encoder;
}

static obs_encoder_t *create_video_encoder(const char *id, const char *name)
{
	obs_encoder_t *encoder = obs_video_encoder_create(id, name, NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	return encoder;
}

static obs_output_t *start_output(obs_encoder_t *encoder, const char *name)
{
	bool audio = obs_encoder_get_type(encoder) == OBS_ENCODER_AUDIO;
	obs_output_t *output = obs_output_create(audio ? AUDIO_OUTPUT_ID : VIDEO_OUTPUT_ID, name, NULL, NULL);
	assert_non_null(output);
	if (audio)
		obs_output_set_audio_encoder(output, encoder, 0);
	else
		obs_output_set_video_encoder(output, encoder);
	if (!obs_output_start(output)) {
		fprintf(stderr, "the test output did not start: %s\n", obs_output_get_last_error(output));
		fail();
	}
	assert_true(obs_output_active(output));
	return output;
}

/* obs_output_stop() ends data capture on a thread; wait for the output to go
 * inactive, which happens after its encoders were stopped. */
static void stop_output(obs_output_t *output)
{
	obs_output_stop(output);
	for (int ms = 0; ms < WAIT_MS && obs_output_active(output); ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_false(obs_output_active(output));
}

/* The first start resets the encoder's run state and connects it; so does the
 * first start after the last stop. A single output is never asked for a
 * keyframe. */
static void test_first_start_resets_and_connects(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_video_encoder(VIDEO_ENCODER_ID, "encoder start first");
	assert_false(video_output_active(video));
	dirty(encoder);

	obs_output_t *output = start_output(encoder, "encoder start first");

	assert_int_equal(num_callbacks(encoder), 1);
	assert_true(has_callback_for(encoder, output));
	assert_true(obs_encoder_active(encoder));
	assert_true(video_output_active(video));
	assert_reset(encoder);
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 0);

	stop_output(output);
	assert_int_equal(num_callbacks(encoder), 0);
	assert_false(obs_encoder_active(encoder));
	assert_false(video_output_active(video));

	/* Started again after the last stop: a first start once more. */
	dirty(encoder);
	assert_true(obs_output_start(output));
	assert_true(obs_output_active(output));

	assert_int_equal(num_callbacks(encoder), 1);
	assert_true(has_callback_for(encoder, output));
	assert_true(obs_encoder_active(encoder));
	assert_true(video_output_active(video));
	assert_reset(encoder);
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 0);
	assert_int_equal(os_atomic_load_long(&create_calls), 2);

	stop_output(output);
	assert_false(video_output_active(video));
	obs_output_release(output);
	obs_encoder_release(encoder);
}

/* A second output joining a running video encoder gets its callback and one
 * keyframe request on the plugin's data; the encoder's run state is not
 * touched and it stays connected. */
static void test_second_video_start_requests_keyframe(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_video_encoder(VIDEO_ENCODER_ID, "encoder start keyframe");
	obs_output_t *a = start_output(encoder, "encoder start keyframe a");
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 0);

	dirty(encoder);
	obs_output_t *b = start_output(encoder, "encoder start keyframe b");

	assert_int_equal(num_callbacks(encoder), 2);
	assert_true(has_callback_for(encoder, a));
	assert_true(has_callback_for(encoder, b));
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 1);
	assert_ptr_equal(keyframe_data, encoder->context.data);
	assert_dirty(encoder);
	assert_true(obs_encoder_active(encoder));
	assert_true(video_output_active(video));
	assert_int_equal(os_atomic_load_long(&create_calls), 1);

	stop_output(a);
	stop_output(b);
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 1);
	assert_false(video_output_active(video));
	obs_output_release(a);
	obs_output_release(b);
	obs_encoder_release(encoder);
}

/* A video plugin without request_keyframe is not asked: the second output is
 * simply added. */
static void test_second_video_start_without_keyframe_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_video_encoder(PLAIN_VIDEO_ENCODER_ID, "encoder start plain");
	obs_output_t *a = start_output(encoder, "encoder start plain a");
	obs_output_t *b = start_output(encoder, "encoder start plain b");

	assert_int_equal(num_callbacks(encoder), 2);
	assert_true(has_callback_for(encoder, a));
	assert_true(has_callback_for(encoder, b));
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 0);
	assert_true(obs_encoder_active(encoder));

	stop_output(a);
	stop_output(b);
	obs_output_release(a);
	obs_output_release(b);
	obs_encoder_release(encoder);
}

/* An audio encoder never asks for a keyframe, even when its plugin has
 * request_keyframe: the second output is only added. */
static void test_second_audio_start_no_keyframe(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_audio_encoder("encoder start audio");
	obs_output_t *a = start_output(encoder, "encoder start audio a");
	assert_int_equal(num_callbacks(encoder), 1);
	assert_true(obs_encoder_active(encoder));

	obs_output_t *b = start_output(encoder, "encoder start audio b");

	assert_int_equal(num_callbacks(encoder), 2);
	assert_true(has_callback_for(encoder, a));
	assert_true(has_callback_for(encoder, b));
	assert_int_equal(os_atomic_load_long(&keyframe_calls), 0);
	assert_true(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&create_calls), 1);

	stop_output(a);
	stop_output(b);
	assert_false(obs_encoder_active(encoder));
	obs_output_release(a);
	obs_output_release(b);
	obs_encoder_release(encoder);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_first_start_resets_and_connects),
		cmocka_unit_test(test_second_video_start_requests_keyframe),
		cmocka_unit_test(test_second_video_start_without_keyframe_callback),
		cmocka_unit_test(test_second_audio_start_no_keyframe),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
