/* The first video packet an output gets from its encoder (#6680).
 *
 * send_packet() in obs-encoder-send-packet.c.h hands every encoded packet to
 * each of the encoder's callbacks. A video encoder's callback that has not
 * had a packet yet waits for the first keyframe: packets before it are
 * dropped for that callback. On that keyframe the encoder's get_sei_data()
 * is asked, and when it gives SEI the callback gets a copy of the packet
 * with the SEI in front of its data; every later packet goes through as it
 * is.
 *
 * The test registers a video encoder whose first packet is not a keyframe,
 * the second is, and the rest are not, each with its own bytes, and an
 * encoded, video-only output that records the packets it gets. The encoder
 * sits on a video output the test drives. Its get_sei_data() gives SEI,
 * returns false, or is not there, per case. Core video needs a graphics
 * module and libobs needs an X display on Linux, so the test skips without
 * one (run under xvfb-run). */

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

#define OUTPUT_ID "test_send_packet_sei_output"
#define ENCODER_SEI_ID "test_send_packet_sei_video"
#define ENCODER_FALSE_ID "test_send_packet_sei_false_video"
#define ENCODER_NONE_ID "test_send_packet_no_sei_video"
#define FRAME_MS 20
#define WAIT_MS 5000
#define MAX_PACKETS 8
#define MAX_BYTES 32
#define PAYLOAD_SIZE 4

static const uint8_t sei_bytes[] = {0x00, 0x00, 0x01, 0x06, 0x05, 0x02, 0xaa, 0x80};

struct recorded {
	uint8_t data[MAX_BYTES];
	size_t size;
	bool keyframe;
	int64_t pts;
};

static struct {
	video_t *video;
	uint64_t next_ts;
	obs_output_t *output;
	pthread_mutex_t mutex;
	struct recorded packets[MAX_PACKETS];
	size_t count;
	atomic_long encodes;
	atomic_long sei_calls;
} h;

static const char *test_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "send packet sei test";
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

/* Encode n (from 0): a keyframe only for n == 1; the data is 0xe0 + n, n,
 * then two 0xff. */
static bool encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received)
{
	UNUSED_PARAMETER(data);
	static uint8_t payload[PAYLOAD_SIZE];
	long n = atomic_fetch_add(&h.encodes, 1);
	payload[0] = (uint8_t)(0xe0 + (n & 0x0f));
	payload[1] = (uint8_t)n;
	payload[2] = 0xff;
	payload[3] = 0xff;
	packet->type = OBS_ENCODER_VIDEO;
	packet->data = payload;
	packet->size = sizeof(payload);
	packet->pts = packet->dts = frame->pts;
	packet->keyframe = n == 1;
	*received = true;
	return true;
}

static bool get_sei(void *data, uint8_t **sei, size_t *size)
{
	UNUSED_PARAMETER(data);
	atomic_fetch_add(&h.sei_calls, 1);
	*sei = (uint8_t *)sei_bytes;
	*size = sizeof(sei_bytes);
	return true;
}

static bool get_sei_false(void *data, uint8_t **sei, size_t *size)
{
	UNUSED_PARAMETER(data);
	atomic_fetch_add(&h.sei_calls, 1);
	*sei = (uint8_t *)sei_bytes;
	*size = sizeof(sei_bytes);
	return false;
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
		r->size = packet->size;
		memcpy(r->data, packet->data, packet->size < MAX_BYTES ? packet->size : MAX_BYTES);
		r->keyframe = packet->keyframe;
		r->pts = packet->pts;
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

static bool three_packets(void)
{
	return packet_count() >= 3;
}

static bool output_inactive(void)
{
	return !obs_output_active(h.output);
}

static void register_encoder(const char *id, bool (*sei)(void *, uint8_t **, size_t *))
{
	struct obs_encoder_info encoder = {
		.id = id,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = test_name,
		.create = encoder_create,
		.destroy = test_destroy,
		.encode = encode,
		.get_sei_data = sei,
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

	register_encoder(ENCODER_SEI_ID, get_sei);
	register_encoder(ENCODER_FALSE_ID, get_sei_false);
	register_encoder(ENCODER_NONE_ID, NULL);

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
	h.next_ts = 1000000000ULL;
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
 * three packets, and stops it. */
static void run(const char *id)
{
	h.count = 0;
	memset(h.packets, 0, sizeof(h.packets));
	atomic_store(&h.encodes, 0);
	atomic_store(&h.sei_calls, 0);

	obs_encoder_t *encoder = obs_video_encoder_create(id, "video", NULL, NULL);
	assert_non_null(encoder);
	obs_encoder_set_video(encoder, h.video);
	h.output = obs_output_create(OUTPUT_ID, "output", NULL, NULL);
	assert_non_null(h.output);
	obs_output_set_video_encoder(h.output, encoder);

	assert_true(obs_output_start(h.output));
	bool got = feed_until(three_packets);
	obs_output_stop(h.output);
	bool stopped = feed_until(output_inactive);

	obs_output_release(h.output);
	h.output = NULL;
	obs_encoder_release(encoder);

	print_message("%s: %zu packets, %ld encodes, %ld get_sei_data calls\n", id, h.count, atomic_load(&h.encodes),
		      atomic_load(&h.sei_calls));
	assert_true(got);
	assert_true(stopped);
}

static void assert_payload(const struct recorded *r, const uint8_t *prefix, size_t prefix_size, long n)
{
	const uint8_t payload[PAYLOAD_SIZE] = {(uint8_t)(0xe0 + (n & 0x0f)), (uint8_t)n, 0xff, 0xff};
	assert_int_equal(r->size, prefix_size + PAYLOAD_SIZE);
	if (prefix_size)
		assert_memory_equal(r->data, prefix, prefix_size);
	assert_memory_equal(r->data + prefix_size, payload, PAYLOAD_SIZE);
}

/* The first packet is dropped (not a keyframe); the keyframe arrives with
 * the SEI in front; the next is plain; the SEI is asked for once. */
static void first_keyframe_carries_sei(void **state)
{
	UNUSED_PARAMETER(state);
	run(ENCODER_SEI_ID);
	assert_true(h.packets[0].keyframe);
	assert_payload(&h.packets[0], sei_bytes, sizeof(sei_bytes), 1);
	assert_false(h.packets[1].keyframe);
	assert_payload(&h.packets[1], NULL, 0, 2);
	assert_payload(&h.packets[2], NULL, 0, 3);
	assert_true(h.packets[0].pts < h.packets[1].pts);
	assert_int_equal(atomic_load(&h.sei_calls), 1);
}

/* get_sei_data() returning false: the keyframe goes through unchanged. */
static void sei_refused_keyframe_unchanged(void **state)
{
	UNUSED_PARAMETER(state);
	run(ENCODER_FALSE_ID);
	assert_true(h.packets[0].keyframe);
	assert_payload(&h.packets[0], NULL, 0, 1);
	assert_payload(&h.packets[1], NULL, 0, 2);
	assert_int_equal(atomic_load(&h.sei_calls), 1);
}

/* No get_sei_data(): the same, still from the first keyframe. */
static void no_sei_callback_keyframe_unchanged(void **state)
{
	UNUSED_PARAMETER(state);
	run(ENCODER_NONE_ID);
	assert_true(h.packets[0].keyframe);
	assert_payload(&h.packets[0], NULL, 0, 1);
	assert_payload(&h.packets[1], NULL, 0, 2);
	assert_int_equal(atomic_load(&h.sei_calls), 0);
}

int main(void)
{
	if (!getenv("DISPLAY"))
		return 77; /* Run with xvfb-run on headless Linux hosts. */
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(first_keyframe_carries_sei),
		cmocka_unit_test(sei_refused_keyframe_unchanged),
		cmocka_unit_test(no_sei_callback_keyframe_unchanged),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
