/* Direct actual-library characterization of add_connection() before its
 * extraction and Rust port (Refs #6307). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * add_connection() is static. obs_encoder_start() calls it when the first
 * callback is added (an output's begin of data capture). The cases reach it
 * through obs_output_start():
 * - an audio encoder on obs_get_audio() (no video, every platform): the start
 *   connects it to the audio mix (encodes reach it) and leaves it active.
 * - two video encoders in one group on a raw video_t (no core video), frame
 *   rate divisors 2 and 3, each started by its own output. The new group's
 *   divisor LCM is 0 (unset). The first start connects the encoder to the
 *   video_t, sets the LCM to 2 (unset becomes 1, then lcm(1, 2)) and the
 *   started count to 1, and does not add the group to the core's ready list.
 *   The second start sets the LCM to lcm(2, 3) = 6 and the count to 2, and
 *   adds the group to the ready list once: one weak reference on the encoder
 *   that completed it. Without core video nothing drains that list. After
 *   both stop (LCM reset to 1), a lone start takes the LCM to lcm(1, 3) = 3.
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

#define OUTPUT_ID "test_encoder_add_connection_output"
#define VIDEO_OUTPUT_ID "test_encoder_add_connection_video_output"
#define ENCODER_ID "test_encoder_add_connection_audio"
#define VIDEO_ENCODER_ID "test_encoder_add_connection_video"
#define WAIT_MS 10000
#define POLL_MS 2

static bool obs_up;
static video_t *video;

static volatile long encode_calls;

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
	return "encoder add connection test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	(void)settings;
	(void)encoder;
	return bzalloc(1);
}

static void encoder_destroy(void *data)
{
	bfree(data);
}

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *pkt, bool *received)
{
	(void)data;
	(void)frame;
	(void)pkt;
	*received = false;
	os_atomic_inc_long(&encode_calls);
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
		.name = "encoder add connection video",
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
		obs_shutdown();
		video_output_close(video);
	}
	return 0;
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

/* The audio encoder is connected to the mix and active. */
static void test_audio_start_connects(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	os_atomic_set_long(&encode_calls, 0);
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, "add connection audio", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	assert_false(obs_encoder_active(encoder));

	/* Not connected yet: nothing reaches it. */
	os_sleep_ms(100);
	assert_int_equal(os_atomic_load_long(&encode_calls), 0);

	obs_output_t *output = start_output(encoder, "add connection audio");
	assert_true(obs_encoder_active(encoder));
	assert_true(encoder->initialized);
	assert_null(encoder->encoder_group);

	/* Connected: the audio thread delivers to the encoder. */
	for (int ms = 0; ms < WAIT_MS && !os_atomic_load_long(&encode_calls); ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_true(os_atomic_load_long(&encode_calls) > 0);

	stop_output(output);
	assert_false(obs_encoder_active(encoder));
	obs_output_release(output);
	obs_encoder_release(encoder);
}

struct group_state {
	uint32_t started;
	uint32_t lcm;
	size_t encoders;
};

static struct group_state read_group(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	struct group_state s = {
		.started = group->num_encoders_started,
		.lcm = group->frame_rate_divisors_lcm,
		.encoders = group->encoders.num,
	};
	pthread_mutex_unlock(&group->mutex);
	return s;
}

static long weak_refs(obs_encoder_t *encoder)
{
	return os_atomic_load_long(&encoder->context.control->ref.weak_refs);
}

static obs_encoder_t *create_video_encoder(const char *name, uint32_t divisor, obs_encoder_group_t *group)
{
	obs_encoder_t *encoder = obs_video_encoder_create(VIDEO_ENCODER_ID, name, NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, video);
	obs_encoder_set_frame_rate_divisor(encoder, divisor);
	assert_int_equal(obs_encoder_get_frame_rate_divisor(encoder), divisor);
	assert_true(obs_encoder_set_group(encoder, group));
	return encoder;
}

/* Each start connects to the video_t, counts the group up and folds its
 * divisor into the LCM; only the start that completes the group puts it on
 * the ready list. */
static void test_group_start_counts_lcm_and_ready(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	obs_encoder_group_t *group = obs_encoder_group_create();
	assert_non_null(group);
	obs_encoder_t *a = create_video_encoder("add connection group a", 2, group);
	obs_encoder_t *b = create_video_encoder("add connection group b", 3, group);

	struct group_state s = read_group(group);
	assert_int_equal(s.started, 0);
	assert_int_equal(s.lcm, 0);
	assert_int_equal(s.encoders, 2);
	assert_false(video_output_active(video));

	/* First start: connected, counted, LCM 2, not ready. */
	long weak_a = weak_refs(a);
	obs_output_t *out_a = start_output(a, "add connection group a");
	long weak_a_delta = weak_refs(a) - weak_a;
	s = read_group(group);
	assert_int_equal(s.started, 1);
	assert_int_equal(s.lcm, 2);
	assert_true(obs_encoder_active(a));
	assert_false(obs_encoder_active(b));
	assert_true(video_output_active(video));

	/* Second start: counted, LCM 6, the group is ready (one more weak
	 * reference on the encoder that completed it than the first start
	 * took). */
	long weak_b = weak_refs(b);
	obs_output_t *out_b = start_output(b, "add connection group b");
	long weak_b_delta = weak_refs(b) - weak_b;
	s = read_group(group);
	assert_int_equal(s.started, 2);
	assert_int_equal(s.lcm, 6);
	assert_true(obs_encoder_active(b));
	assert_int_equal(weak_b_delta, weak_a_delta + 1);
	assert_int_equal(weak_refs(a) - weak_a, weak_a_delta);

	stop_output(out_a);
	stop_output(out_b);
	s = read_group(group);
	assert_int_equal(s.started, 0);
	assert_int_equal(s.lcm, 1);
	assert_false(video_output_active(video));

	/* A lone start after the reset: LCM lcm(1, 3), not ready. */
	obs_output_release(out_b);
	weak_b = weak_refs(b);
	out_b = start_output(b, "add connection group b again");
	s = read_group(group);
	assert_int_equal(s.started, 1);
	assert_int_equal(s.lcm, 3);
	assert_int_equal(weak_refs(b) - weak_b, weak_a_delta);
	assert_true(video_output_active(video));
	stop_output(out_b);

	obs_encoder_group_destroy(group);
	obs_output_release(out_a);
	obs_output_release(out_b);
	obs_encoder_release(a);
	obs_encoder_release(b);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_audio_start_connects),
		cmocka_unit_test(test_group_start_counts_lcm_and_ready),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
