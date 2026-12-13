/* What an encoder plugin sees of do_encode() (#6690).
 *
 * do_encode() in obs-encoder-do-encode.c.h runs each frame of a non-texture
 * encoder through the plugin's encode(): the packet it gets is zeroed but
 * for its timebase (the encoder's timebase_num times its frame rate
 * divisor, over timebase_den) and its encoder, and received starts false.
 * An obs_encoder_update() on an active encoder is deferred to the encode
 * thread: do_encode() clears the request and calls the plugin's update()
 * once, just before the next encode().
 *
 * The test registers a video encoder that records each packet it gets and
 * each update(), and an encoded, video-only output. The encoder sits on a
 * 50 fps video output the test drives, with a frame rate divisor of 2.
 * Core video needs a graphics module and libobs needs an X display on
 * Linux, so the test skips without one (run under xvfb-run). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <obs-module.h>
#include <media-io/video-frame.h>
#include <util/platform.h>
#include <util/threading.h>

#define OUTPUT_ID "test_do_encode_output"
#define ENCODER_ID "test_do_encode_video"
#define FRAME_MS 20
#define FIRST_TS_NS 1000000000ULL
#define WAIT_MS 5000
#define MAX_ENCODES 64
#define UPDATE_AFTER 3
#define WANT_ENCODES 6

/* One encode() as the plugin saw it on entry. */
struct seen {
	struct encoder_packet packet;
	bool received;
	/* update() calls made before this encode(). */
	int updates_before;
};

static struct {
	video_t *video;
	uint64_t next_ts;
	obs_encoder_t *encoder;
	obs_output_t *output;
	pthread_mutex_t mutex;
	struct seen encodes[MAX_ENCODES];
	size_t count;
	int updates;
	bool update_off_thread;
	pthread_t encode_thread;
	bool have_thread;
} h;

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "do encode test";
}

static void *encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void test_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool encoder_update(void *data, obs_data_t *settings)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(settings);
	pthread_mutex_lock(&h.mutex);
	h.updates++;
	if (!h.have_thread || !pthread_equal(h.encode_thread, pthread_self()))
		h.update_off_thread = true;
	pthread_mutex_unlock(&h.mutex);
	return true;
}

static uint8_t payload[4] = {0x00, 0x00, 0x01, 0x65};

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	pthread_mutex_lock(&h.mutex);
	if (h.count < MAX_ENCODES) {
		struct seen *s = &h.encodes[h.count];
		s->packet = *packet;
		s->received = *received;
		s->updates_before = h.updates;
	}
	h.count++;
	h.encode_thread = pthread_self();
	h.have_thread = true;
	pthread_mutex_unlock(&h.mutex);

	packet->type = OBS_ENCODER_VIDEO;
	packet->data = payload;
	packet->size = sizeof(payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts;
	packet->keyframe = true;
	*received = true;
	return true;
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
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
	UNUSED_PARAMETER(ts);
	obs_output_end_data_capture(data);
}

static void output_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static size_t encode_count(void)
{
	pthread_mutex_lock(&h.mutex);
	size_t count = h.count;
	pthread_mutex_unlock(&h.mutex);
	return count;
}

static void feed_frame(void)
{
	struct video_frame frame;
	if (video_output_lock_frame(h.video, &frame, 1, h.next_ts)) {
		memset(frame.data[0], 0, frame.linesize[0] * 64);
		video_output_unlock_frame(h.video);
	}
	h.next_ts += FRAME_MS * 1000000ULL;
	os_sleep_ms(FRAME_MS);
}

static bool feed_until(bool (*done)(void))
{
	for (int t = 0; t < WAIT_MS; t += FRAME_MS) {
		if (done())
			return true;
		feed_frame();
	}
	return done();
}

static bool enough_to_update(void)
{
	return encode_count() >= UPDATE_AFTER;
}

static bool enough_encodes(void)
{
	return encode_count() >= WANT_ENCODES;
}

static bool output_inactive(void)
{
	return !obs_output_active(h.output);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(obs_startup("en-US", NULL, NULL));
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 50,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_RGBA,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	assert_int_equal(obs_reset_video(&ovi), OBS_VIDEO_SUCCESS);

	struct obs_encoder_info encoder = {
		.id = ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = encode,
		.update = encoder_update,
	};
	obs_register_encoder(&encoder);

	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
		.get_name = test_name,
		.create = output_create,
		.destroy = test_destroy,
		.start = output_start,
		.stop = output_stop,
		.encoded_packet = output_packet,
	};
	obs_register_output(&output);

	struct video_output_info vi = {
		.name = "driven video",
		.format = VIDEO_FORMAT_RGBA,
		.fps_num = 50,
		.fps_den = 1,
		.width = 64,
		.height = 64,
		.cache_size = 8,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_FULL,
	};
	assert_int_equal(video_output_open(&h.video, &vi), VIDEO_OUTPUT_SUCCESS);
	h.next_ts = FIRST_TS_NS;
	assert_int_equal(pthread_mutex_init(&h.mutex, NULL), 0);
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	pthread_mutex_destroy(&h.mutex);
	video_output_close(h.video);
	obs_shutdown();
	return 0;
}

/* Starts the output, feeds frames until UPDATE_AFTER encodes, updates the
 * active encoder, feeds until WANT_ENCODES, and stops. */
static void encode_with_an_update(void **state)
{
	UNUSED_PARAMETER(state);
	h.encoder = obs_video_encoder_create(ENCODER_ID, "video", NULL, NULL);
	assert_non_null(h.encoder);
	obs_encoder_set_video(h.encoder, h.video);
	assert_true(obs_encoder_set_frame_rate_divisor(h.encoder, 2));
	h.output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(h.output);
	obs_output_set_video_encoder(h.output, h.encoder);

	/* An update while inactive runs at once, not in do_encode(). */
	pthread_mutex_lock(&h.mutex);
	h.updates = 0;
	h.update_off_thread = false;
	h.have_thread = false;
	pthread_mutex_unlock(&h.mutex);

	assert_true(obs_output_start(h.output));
	bool started = feed_until(enough_to_update);

	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 1234);
	obs_encoder_update(h.encoder, settings);
	obs_data_release(settings);
	pthread_mutex_lock(&h.mutex);
	int updates_at_request = h.updates;
	size_t encodes_at_request = h.count;
	pthread_mutex_unlock(&h.mutex);

	bool got = feed_until(enough_encodes);
	obs_output_stop(h.output);
	bool stopped = feed_until(output_inactive);
	os_sleep_ms(200);

	obs_output_release(h.output);
	h.output = NULL;
	obs_encoder_t *encoder = h.encoder;
	h.encoder = NULL;

	print_message("%zu encodes, %d updates (%d when requested after %zu encodes)\n", h.count, h.updates,
		      updates_at_request, encodes_at_request);
	assert_true(started);
	assert_true(got);
	assert_true(stopped);

	/* Every packet the plugin got: zeroed but for the timebase (1/50 by a
	 * divisor of 2) and the encoder; received false. */
	size_t count = h.count < MAX_ENCODES ? h.count : MAX_ENCODES;
	for (size_t i = 0; i < count; i++) {
		const struct seen *s = &h.encodes[i];
		assert_int_equal(s->packet.timebase_num, 2);
		assert_int_equal(s->packet.timebase_den, 50);
		assert_ptr_equal(s->packet.encoder, encoder);
		assert_null(s->packet.data);
		assert_int_equal(s->packet.size, 0);
		assert_int_equal(s->packet.pts, 0);
		assert_int_equal(s->packet.dts, 0);
		assert_int_equal(s->packet.type, 0);
		assert_false(s->packet.keyframe);
		assert_int_equal(s->packet.dts_usec, 0);
		assert_int_equal(s->packet.sys_dts_usec, 0);
		assert_int_equal(s->packet.track_idx, 0);
		assert_false(s->received);
	}

	/* The update was deferred, then ran once on the encode thread before
	 * an encode after the request. */
	assert_int_equal(updates_at_request, 0);
	assert_int_equal(h.updates, 1);
	assert_false(h.update_off_thread);
	assert_int_equal(h.encodes[0].updates_before, 0);
	assert_int_equal(h.encodes[count - 1].updates_before, 1);
	size_t first_after = 0;
	for (size_t i = 0; i < count; i++) {
		if (h.encodes[i].updates_before == 1) {
			first_after = i;
			break;
		}
	}
	assert_true(first_after >= encodes_at_request);

	obs_encoder_release(encoder);
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(encode_with_an_update),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
