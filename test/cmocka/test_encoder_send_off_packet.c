/* The timestamps an output gets on its encoder's packets (#6687).
 *
 * send_off_encoder_packet() in obs-encoder-send-packets.c.h stamps every
 * received packet before it reaches the encoder's callbacks: the first
 * received packet's DTS becomes the encoder's offset, once, and each
 * packet's dts_usec is the encoder's start time (the first frame's
 * timestamp) plus its DTS less that offset, so the first packet an output
 * gets sits at the first frame's time whatever its DTS. sys_dts_usec adds the
 * pause offset (0 here). Each received video packet counts one encoded frame.
 *
 * The test registers video encoders that give packets with DTS = PTS, with
 * DTS = PTS - 2 (a decoder delay), and one that receives nothing on its first
 * encode, and an encoded, video-only output that records the packets it
 * gets. The encoder sits on a video output the test drives with frames
 * 20 ms apart from 1 s. Core video needs a graphics module and libobs needs
 * an X display on Linux, so the test skips without one (run under
 * xvfb-run). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <obs-module.h>
#include <media-io/video-frame.h>
#include <util/platform.h>
#include <util/threading.h>

#define OUTPUT_ID "test_send_off_output"
#define ENCODER_PLAIN_ID "test_send_off_plain_video"
#define ENCODER_DELAY_ID "test_send_off_delay_video"
#define ENCODER_LATE_ID "test_send_off_late_video"
#define FRAME_MS 20
#define FRAME_USEC (FRAME_MS * 1000)
#define FIRST_TS_NS 1000000000ULL
#define WAIT_MS 5000
#define MAX_PACKETS 8
#define WANT_PACKETS 4

struct recorded {
	int64_t pts;
	int64_t dts;
	int64_t dts_usec;
	int64_t sys_dts_usec;
};

static struct {
	video_t *video;
	uint64_t next_ts;
	obs_output_t *output;
	pthread_mutex_t mutex;
	struct recorded packets[MAX_PACKETS];
	size_t count;
	atomic_long encodes;
	atomic_long received;
} h;

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "send off packet test";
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

static bool fill(struct encoder_frame *frame, struct encoder_packet *packet, int64_t dts_delay, bool *received)
{
	atomic_fetch_add(&h.received, 1);
	packet->type = OBS_ENCODER_VIDEO;
	packet->data = payload;
	packet->size = sizeof(payload);
	packet->pts = frame->pts;
	packet->dts = frame->pts - dts_delay;
	packet->keyframe = true;
	*received = true;
	return true;
}

static bool encode_plain(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	atomic_fetch_add(&h.encodes, 1);
	return fill(frame, packet, 0, received);
}

static bool encode_delay(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	atomic_fetch_add(&h.encodes, 1);
	return fill(frame, packet, 2, received);
}

/* The first encode gives nothing (an encoder filling its pipeline). */
static bool encode_late(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	if (atomic_fetch_add(&h.encodes, 1) == 0) {
		*received = false;
		return true;
	}
	return fill(frame, packet, 0, received);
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
	if (!packet)
		return;
	pthread_mutex_lock(&h.mutex);
	if (h.count < MAX_PACKETS) {
		struct recorded *r = &h.packets[h.count];
		r->pts = packet->pts;
		r->dts = packet->dts;
		r->dts_usec = packet->dts_usec;
		r->sys_dts_usec = packet->sys_dts_usec;
	}
	h.count++;
	pthread_mutex_unlock(&h.mutex);
}

static size_t packet_count(void)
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

static bool enough_packets(void)
{
	return packet_count() >= WANT_PACKETS;
}

static bool output_inactive(void)
{
	return !obs_output_active(h.output);
}

static void register_encoder(const char *id,
			     bool (*encode)(void *, struct encoder_frame *, struct encoder_packet *, bool *))
{
	struct obs_encoder_info encoder = {
		.id = id,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = encode,
	};
	obs_register_encoder(&encoder);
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

	register_encoder(ENCODER_PLAIN_ID, encode_plain);
	register_encoder(ENCODER_DELAY_ID, encode_delay);
	register_encoder(ENCODER_LATE_ID, encode_late);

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

/* Starts an output on a new encoder of type `id`, feeds frames until it has
 * WANT_PACKETS packets, and stops it; the encoder's frame count and the
 * encodes that received a packet, read before the stop. */
static void run(const char *id, uint32_t *encoded_frames, long *received)
{
	h.count = 0;
	memset(h.packets, 0, sizeof(h.packets));
	atomic_store(&h.encodes, 0);
	atomic_store(&h.received, 0);

	obs_encoder_t *encoder = obs_video_encoder_create(id, "video", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, h.video);
	h.output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(h.output);
	obs_output_set_video_encoder(h.output, encoder);

	assert_true(obs_output_start(h.output));
	bool got = feed_until(enough_packets);
	obs_output_stop(h.output);
	bool stopped = feed_until(output_inactive);

	/* Encoding has ended with the capture; let a frame still in the video
	 * queue drain so both counts are final. */
	os_sleep_ms(200);
	*encoded_frames = obs_encoder_get_encoded_frames(encoder);
	*received = atomic_load(&h.received);

	obs_output_release(h.output);
	h.output = NULL;
	obs_encoder_release(encoder);

	print_message("%s: %zu packets, %ld encodes, %ld received, %u encoded frames\n", id, h.count,
		      atomic_load(&h.encodes), *received, *encoded_frames);
	assert_true(got);
	assert_true(stopped);
}

/* The first packet at the first frame's time, a multiple of the frame time
 * from 1 s; each later one its PTS step of frames after it; sys_dts_usec the
 * same with no pause. */
static void assert_stamps(void)
{
	const struct recorded *first = &h.packets[0];
	if (first->dts_usec < (int64_t)(FIRST_TS_NS / 1000) || (first->dts_usec - 1000000) % FRAME_USEC != 0) {
		fprintf(stderr, "first dts_usec %lld is not a frame time from 1 s\n", (long long)first->dts_usec);
		fail();
	}
	for (size_t i = 0; i < WANT_PACKETS; i++) {
		const struct recorded *r = &h.packets[i];
		assert_int_equal(r->sys_dts_usec, r->dts_usec);
		assert_int_equal(r->dts_usec - first->dts_usec, (r->dts - first->dts) * FRAME_USEC);
	}
}

/* DTS = PTS: dts_usec follows the frames; every packet counted. */
static void stamps_follow_the_frames(void **state)
{
	UNUSED_PARAMETER(state);
	uint32_t frames;
	long received;
	run(ENCODER_PLAIN_ID, &frames, &received);
	assert_stamps();
	assert_int_equal(h.packets[0].dts, h.packets[0].pts);
	assert_int_equal(frames, (uint32_t)received);
}

/* A decoder delay (DTS = PTS - 2): the first DTS is the offset, so the first
 * packet still sits at the first frame's time. */
static void first_dts_is_the_offset(void **state)
{
	UNUSED_PARAMETER(state);
	uint32_t frames;
	long received;
	run(ENCODER_DELAY_ID, &frames, &received);
	assert_stamps();
	assert_int_equal(h.packets[0].dts, h.packets[0].pts - 2);
	assert_int_equal(frames, (uint32_t)received);
}

/* An encode that receives nothing is not counted and takes no offset: the
 * first received packet does. */
static void unreceived_encode_is_not_counted(void **state)
{
	UNUSED_PARAMETER(state);
	uint32_t frames;
	long received;
	run(ENCODER_LATE_ID, &frames, &received);
	assert_stamps();
	assert_int_equal(frames, (uint32_t)received);
	assert_true(atomic_load(&h.encodes) == received + 1);
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(stamps_follow_the_frames),
		cmocka_unit_test(first_dts_is_the_offset),
		cmocka_unit_test(unreceived_encode_is_not_counted),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
