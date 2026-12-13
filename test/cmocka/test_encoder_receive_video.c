/* What an encoder plugin sees of receive_video() (#6693).
 *
 * receive_video() in obs-encoder-receive-video.c.h is the raw-video
 * callback of a non-texture encoder: for each frame of its video output it
 * hands do_encode() an encoder_frame that is zeroed but for the frame's
 * planes (data and line sizes), frames = 1 and pts = the encoder's cur_pts,
 * and after each successful encode it steps cur_pts by timebase_num times
 * the frame rate divisor. The first frame it encodes sets the encoder's
 * start time, which the output's first packet timestamps are measured from.
 *
 * The test registers a video encoder that records each frame it gets and
 * an encoded, video-only output. The encoder sits on a 50 fps video output
 * the test drives, with a frame rate divisor of 2. Core video needs a
 * graphics module and libobs needs an X display on Linux, so the test
 * skips without one (run under xvfb-run). */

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

#define OUTPUT_ID "test_receive_video_output"
#define ENCODER_ID "test_receive_video_video"
#define WIDTH 64
#define FRAME_MS 20
#define FIRST_TS_NS 1000000000ULL
#define WAIT_MS 5000
#define MAX_ENCODES 64
#define WANT_ENCODES 6

static struct {
	video_t *video;
	uint64_t next_ts;
	obs_output_t *output;
	pthread_mutex_t mutex;
	struct encoder_frame frames[MAX_ENCODES];
	size_t count;
} h;

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "receive video test";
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

static uint8_t payload[4] = {0x00, 0x00, 0x01, 0x65};

static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	pthread_mutex_lock(&h.mutex);
	if (h.count < MAX_ENCODES)
		h.frames[h.count] = *frame;
	h.count++;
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
		memset(frame.data[0], 0, frame.linesize[0] * WIDTH);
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
		.base_width = WIDTH,
		.base_height = WIDTH,
		.output_width = WIDTH,
		.output_height = WIDTH,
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
		.width = WIDTH,
		.height = WIDTH,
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

/* Starts the output, feeds frames until WANT_ENCODES encodes, and stops. */
static void frames_carry_planes_and_stepped_pts(void **state)
{
	UNUSED_PARAMETER(state);
	obs_encoder_t *encoder = obs_video_encoder_create(ENCODER_ID, "video", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, h.video);
	assert_true(obs_encoder_set_frame_rate_divisor(encoder, 2));
	h.output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(h.output);
	obs_output_set_video_encoder(h.output, encoder);

	assert_true(obs_output_start(h.output));
	bool got = feed_until(enough_encodes);
	obs_output_stop(h.output);
	bool stopped = feed_until(output_inactive);
	os_sleep_ms(200);

	obs_output_release(h.output);
	h.output = NULL;

	print_message("%zu encodes\n", h.count);
	assert_true(got);
	assert_true(stopped);

	/* Every frame the plugin got: one frame, the RGBA plane of the video
	 * output (WIDTH * 4 bytes a line) and no other, and a pts that starts
	 * at 0 and steps by timebase_num (1 at 50 fps) times the divisor (2). */
	size_t count = h.count < MAX_ENCODES ? h.count : MAX_ENCODES;
	for (size_t i = 0; i < count; i++) {
		const struct encoder_frame *f = &h.frames[i];
		assert_int_equal(f->frames, 1);
		assert_int_equal(f->pts, (int64_t)(2 * i));
		assert_non_null(f->data[0]);
		assert_int_equal(f->linesize[0], WIDTH * 4);
		for (size_t p = 1; p < MAX_AV_PLANES; p++) {
			assert_null(f->data[p]);
			assert_int_equal(f->linesize[p], 0);
		}
	}

	obs_encoder_release(encoder);
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(frames_carry_planes_and_stepped_pts),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
