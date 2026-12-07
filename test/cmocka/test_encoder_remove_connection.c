/* Direct actual-library characterization of remove_connection() before its
 * extraction and Rust port (Refs #6296). Preserve these assertions unchanged
 * through the later Rust swap.
 *
 * remove_connection() is static. Both stop paths end with it:
 * obs_encoder_stop() with shutdown true when the last callback goes (an
 * output's end of data capture), and full_stop() with shutdown false on an
 * encode error (test_encoder_full_stop). The cases reach it through
 * obs_output_stop():
 * - an audio encoder on obs_get_audio() (no video, every platform): the stop
 *   disconnects it from the audio mix (no more encodes reach it), shuts the
 *   plugin down once, and leaves it uninitialized and inactive.
 * - two video encoders in one group on a raw video_t (no core video), frame
 *   rate divisors 1 and 2, each started by its own output. The first stop
 *   takes the group's started count to 1 and leaves its start timestamp,
 *   divisor LCM and reconfigure state alone; the last stop takes it to 0 and
 *   resets the start timestamp to 0, the LCM to 1 and the reconfigure state.
 *   Without core video nothing else writes the start timestamp or the
 *   reconfigure state, so the case seeds them while both encoders run.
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

#define OUTPUT_ID "test_encoder_remove_connection_output"
#define VIDEO_OUTPUT_ID "test_encoder_remove_connection_video_output"
#define ENCODER_ID "test_encoder_remove_connection_audio"
#define VIDEO_ENCODER_ID "test_encoder_remove_connection_video"
#define WAIT_MS 10000
#define POLL_MS 2

static bool obs_up;
static video_t *video;

static volatile long create_calls;
static volatile long destroy_calls;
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
	return "encoder remove connection test";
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
		.name = "encoder remove connection video",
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

static void reset_record(void)
{
	os_atomic_set_long(&create_calls, 0);
	os_atomic_set_long(&destroy_calls, 0);
	os_atomic_set_long(&encode_calls, 0);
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

/* The audio encoder is disconnected from the mix, shut down once, and left
 * uninitialized and inactive. */
static void test_audio_stop_disconnects_and_shuts_down(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_t *encoder = obs_audio_encoder_create(ENCODER_ID, "remove connection audio", NULL, 0, NULL);
	assert_non_null(encoder);
	obs_encoder_set_audio(encoder, obs_get_audio());
	obs_output_t *output = start_output(encoder, "remove connection audio");

	/* Connected: the audio thread delivers to the encoder. */
	for (int ms = 0; ms < WAIT_MS && !os_atomic_load_long(&encode_calls); ms += POLL_MS)
		os_sleep_ms(POLL_MS);
	assert_true(os_atomic_load_long(&encode_calls) > 0);
	assert_true(obs_encoder_active(encoder));
	assert_true(encoder->initialized);
	assert_non_null(encoder->context.data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 0);

	stop_output(output);

	assert_false(obs_encoder_active(encoder));
	assert_false(encoder->initialized);
	assert_null(encoder->context.data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);

	/* Disconnected: no more encodes reach it. */
	long encodes = os_atomic_load_long(&encode_calls);
	os_sleep_ms(100);
	assert_int_equal(os_atomic_load_long(&encode_calls), encodes);

	obs_output_release(output);
	obs_encoder_release(encoder);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);
}

struct group_state {
	uint32_t started;
	uint64_t start_timestamp;
	uint32_t lcm;
	uint64_t reconfigure_request;
	int64_t next_pts;
	uint32_t encoders_updated_next_pts;
	uint32_t encoders_reconfigured;
	bool reconfigure_again;
	bool destroy_on_stop;
	size_t encoders;
};

static struct group_state read_group(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	struct group_state s = {
		.started = group->num_encoders_started,
		.start_timestamp = group->start_timestamp,
		.lcm = group->frame_rate_divisors_lcm,
		.reconfigure_request = group->reconfigure_request,
		.next_pts = group->next_pts,
		.encoders_updated_next_pts = group->encoders_updated_next_pts,
		.encoders_reconfigured = group->encoders_reconfigured,
		.reconfigure_again = group->reconfigure_again,
		.destroy_on_stop = group->destroy_on_stop,
		.encoders = group->encoders.num,
	};
	pthread_mutex_unlock(&group->mutex);
	return s;
}

static void seed_group(obs_encoder_group_t *group)
{
	pthread_mutex_lock(&group->mutex);
	group->start_timestamp = 123456789;
	group->reconfigure_request = 42;
	group->next_pts = 7;
	group->encoders_updated_next_pts = 1;
	group->encoders_reconfigured = 1;
	group->reconfigure_again = true;
	pthread_mutex_unlock(&group->mutex);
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

/* The first of two grouped encoders to stop only counts the group down; the
 * last one resets the group's start, LCM and reconfigure state. */
static void test_group_reset_on_last_stop_only(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset_record();
	obs_encoder_group_t *group = obs_encoder_group_create();
	assert_non_null(group);
	obs_encoder_t *a = create_video_encoder("remove connection group a", 1, group);
	obs_encoder_t *b = create_video_encoder("remove connection group b", 2, group);

	obs_output_t *out_a = start_output(a, "remove connection group a");
	obs_output_t *out_b = start_output(b, "remove connection group b");
	struct group_state s = read_group(group);
	assert_int_equal(s.started, 2);
	assert_int_equal(s.lcm, 2);
	assert_int_equal(s.encoders, 2);
	assert_true(obs_encoder_active(a));
	assert_true(obs_encoder_active(b));

	seed_group(group);

	/* First stop: counted down, nothing reset. */
	stop_output(out_a);
	s = read_group(group);
	assert_int_equal(s.started, 1);
	assert_true(s.start_timestamp == 123456789);
	assert_int_equal(s.lcm, 2);
	assert_true(s.reconfigure_request == 42);
	assert_true(s.next_pts == 7);
	assert_int_equal(s.encoders_updated_next_pts, 1);
	assert_int_equal(s.encoders_reconfigured, 1);
	assert_true(s.reconfigure_again);
	assert_false(obs_encoder_active(a));
	assert_false(a->initialized);
	assert_null(a->context.data);
	assert_true(obs_encoder_active(b));
	assert_true(b->initialized);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 1);

	/* Last stop: the group is idle and reset. */
	stop_output(out_b);
	s = read_group(group);
	assert_int_equal(s.started, 0);
	assert_true(s.start_timestamp == 0);
	assert_int_equal(s.lcm, 1);
	assert_true(s.reconfigure_request == 0);
	assert_true(s.next_pts == 0);
	assert_int_equal(s.encoders_updated_next_pts, 0);
	assert_int_equal(s.encoders_reconfigured, 0);
	assert_false(s.reconfigure_again);
	assert_false(s.destroy_on_stop);
	assert_int_equal(s.encoders, 2);
	assert_ptr_equal(a->encoder_group, group);
	assert_ptr_equal(b->encoder_group, group);
	assert_false(obs_encoder_active(b));
	assert_false(b->initialized);
	assert_null(b->context.data);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 2);

	/* The group starts again from the reset state. */
	obs_output_release(out_a);
	out_a = start_output(a, "remove connection group a again");
	s = read_group(group);
	assert_int_equal(s.started, 1);
	assert_int_equal(s.lcm, 1);
	stop_output(out_a);
	s = read_group(group);
	assert_int_equal(s.started, 0);
	assert_int_equal(s.lcm, 1);

	obs_encoder_group_destroy(group);
	assert_null(a->encoder_group);
	assert_null(b->encoder_group);
	obs_output_release(out_a);
	obs_output_release(out_b);
	obs_encoder_release(a);
	obs_encoder_release(b);
	assert_int_equal(os_atomic_load_long(&destroy_calls), 3);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_audio_stop_disconnects_and_shuts_down),
		cmocka_unit_test(test_group_reset_on_last_stop_only),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
