/* Direct actual-library characterization of obs_encoder_stop() before its
 * extraction and Rust port (Refs #6277). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * obs_encoder_stop() is not exported. The cases reach it the way outputs do:
 * an audio output starts its audio encoder on obs_get_audio() with
 * obs_output_start() and stops it with obs_output_stop(), whose end of data
 * capture stops each of the output's encoders. That needs no video, so the
 * cases run on every platform:
 * - one audio encoder shared by two audio outputs: the first output's stop erases its
 *   callback only; the encoder stays connected and active with its plugin
 *   data. The second output's stop erases the last callback, so the encoder
 *   disconnects, is shut down (the plugin's destroy runs once) and goes
 *   inactive.
 *
 * Encoder groups hold video encoders, so the group cases use a video encoder on
 * a raw video_t (no core video), with a video output:
 * - an encoder in a group that is destroyed while the encoder runs: the
 *   destroy is deferred (destroy_on_stop), and the encoder's last stop
 *   destroys the group, which takes the encoder out of it and drops the
 *   group's reference.
 * - an encoder in a group nobody destroyed: the last stop resets the group's
 *   started count and leaves the group and the encoder in it.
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

#define OUTPUT_ID "test_encoder_stop_output"
#define VIDEO_OUTPUT_ID "test_encoder_stop_video_output"
#define ENCODER_ID "test_encoder_stop_audio"
#define VIDEO_ENCODER_ID "test_encoder_stop_video"
#define WAIT_MS 10000
#define POLL_MS 2

static bool obs_up;
static video_t *video;

static volatile long create_calls;
static volatile long destroy_calls;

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
	return "encoder stop test";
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
		.id = OUTPUT_ID,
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
		.id = ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = type_name,
		.create = encoder_create,
		.destroy = encoder_destroy,
		.encode = encode,
		.get_frame_size = frame_size,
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
	};
	obs_register_encoder(&video_encoder);

	struct video_output_info voi = {
		.name = "encoder stop video",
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
		/* The video output's thread uses libobs's profiler name store:
		 * stop it before obs_shutdown() frees that store. */
		video_output_close(video);
		obs_shutdown();
	}
	return 0;
}

static void reset_record(void)
{
	os_atomic_set_long(&create_calls, 0);
	os_atomic_set_long(&destroy_calls, 0);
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

static uint32_t group_started(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	uint32_t started = group->num_encoders_started;
	pthread_mutex_unlock(&group->mutex);
	return started;
}

static long refs(obs_encoder_t *encoder)
{
	return os_atomic_load_long(&encoder->context.control->ref.refs);
}

static obs_encoder_t *create_encoder(const char *name)
{
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, name, NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	return encoder;
}

static obs_encoder_t *create_video_encoder(const char *name)
{
	obs_encoder_t *encoder = obs_video_encoder_create(VIDEO_ENCODER_ID, name, NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	return encoder;
}

static obs_output_t *start_output(obs_encoder_t *encoder, const char *name)
{
	bool audio = obs_encoder_get_type(encoder) == OBS_ENCODER_AUDIO;
	obs_output_t *output = obs_output_create(audio ? OUTPUT_ID : VIDEO_OUTPUT_ID, name, NULL, NULL);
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

/* One encoder, two outputs. The first stop only erases that output's
 * callback; the last one disconnects the encoder, shuts it down and makes it
 * inactive. */
static void test_shared_encoder_stops_on_last_callback(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_encoder("encoder stop shared");
	obs_output_t *a = start_output(encoder, "encoder stop a");
	obs_output_t *b = start_output(encoder, "encoder stop b");

	assert_int_equal(num_callbacks(encoder), 2);
	assert_true(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&create_calls), 1);
	void *data = encoder->context.data;
	assert_non_null(data);

	stop_output(a);

	assert_int_equal(num_callbacks(encoder), 1);
	assert_false(has_callback_for(encoder, a));
	assert_true(has_callback_for(encoder, b));
	assert_true(obs_encoder_active(encoder));
	assert_true(encoder->initialized);
	assert_ptr_equal(encoder->context.data, data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 0);

	stop_output(b);

	assert_int_equal(num_callbacks(encoder), 0);
	assert_false(obs_encoder_active(encoder));
	assert_false(encoder->initialized);
	assert_null(encoder->context.data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);

	obs_output_release(a);
	obs_output_release(b);
	obs_encoder_release(encoder);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);
}

/* A group destroyed while its encoder runs waits for the encoder's last stop,
 * which destroys it: the encoder leaves the group and the group's reference to
 * it is dropped. */
static void test_group_destroyed_while_started_goes_on_stop(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_video_encoder("encoder stop grouped");
	obs_encoder_group_t *group = obs_encoder_group_create();
	assert_non_null(group);
	long refs_alone = refs(encoder);
	assert_true(obs_encoder_set_group(encoder, group));
	assert_int_equal(refs(encoder), refs_alone + 1);

	obs_output_t *output = start_output(encoder, "encoder stop grouped");
	assert_int_equal(group_started(group), 1);
	long refs_running = refs(encoder);

	obs_encoder_group_destroy(group);
	assert_ptr_equal(encoder->encoder_group, group);
	assert_true(group->destroy_on_stop);
	assert_int_equal(group_started(group), 1);
	assert_int_equal(refs(encoder), refs_running);

	stop_output(output);

	assert_null(encoder->encoder_group);
	assert_int_equal(refs(encoder), refs_running - 1);
	assert_int_equal(num_callbacks(encoder), 0);
	assert_false(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);

	obs_output_release(output);
	obs_encoder_release(encoder);
}

/* A group nobody destroyed stays: the last stop resets its started count, and
 * the encoder is still in it. */
static void test_live_group_kept_on_stop(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = create_video_encoder("encoder stop live group");
	obs_encoder_group_t *group = obs_encoder_group_create();
	assert_non_null(group);
	assert_true(obs_encoder_set_group(encoder, group));

	obs_output_t *output = start_output(encoder, "encoder stop live group");
	assert_int_equal(group_started(group), 1);
	long refs_grouped = refs(encoder);

	stop_output(output);

	assert_ptr_equal(encoder->encoder_group, group);
	assert_false(group->destroy_on_stop);
	assert_int_equal(group_started(group), 0);
	assert_int_equal(refs(encoder), refs_grouped);
	assert_false(obs_encoder_active(encoder));
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);

	obs_encoder_group_destroy(group);
	assert_null(encoder->encoder_group);
	assert_int_equal(refs(encoder), refs_grouped - 1);
	obs_output_release(output);
	obs_encoder_release(encoder);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_shared_encoder_stops_on_last_callback),
		cmocka_unit_test(test_group_destroyed_while_started_goes_on_stop),
		cmocka_unit_test(test_live_group_kept_on_stop),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
