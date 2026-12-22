#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include "flv-mux.h"

/* The enhanced RTMP audio tags that rtmp-stream and flv-output build for
 * every audio track, plus the empty packet regression: an empty packet used
 * to return without setting *output, and both callers then bfree()d an
 * uninitialized pointer. */

static struct encoder_packet audio_packet(uint8_t *data, size_t size)
{
	struct encoder_packet packet = {0};
	packet.type = OBS_ENCODER_AUDIO;
	packet.timebase_num = 1;
	packet.timebase_den = 1000;
	packet.pts = 1234;
	packet.dts = 1234;
	packet.data = data;
	packet.size = size;
	return packet;
}

static void test_audio_frames_tag(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0x21, 0x10, 0x05};
	struct encoder_packet packet = audio_packet(payload, sizeof(payload));
	/* tag type, data size (payload + 5), timestamp 1234 ms, extended
	 * timestamp, stream id, AUDIO_HEADER_EX | FRAMES, fourcc, payload,
	 * previous tag size (11 + 8) */
	const uint8_t want[] = {0x08, 0,   0,   8,   0,    0x04, 0xd2, 0, 0, 0, 0, 0x91,
				'm',  'p', '4', 'a', 0x21, 0x10, 0x05, 0, 0, 0, 19};
	uint8_t *out = NULL;
	size_t size = 0;

	flv_packet_audio_frames(&packet, AUDIO_CODEC_AAC, 0, &out, &size, 0);
	assert_int_equal(size, sizeof(want));
	assert_memory_equal(out, want, sizeof(want));
	bfree(out);
}

static void test_audio_multitrack_start_tag(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0x12, 0x10};
	struct encoder_packet packet = audio_packet(payload, sizeof(payload));
	/* a track other than 0: AUDIO_HEADER_EX | MULTITRACK, then
	 * ONE_TRACK | SEQ_START, the fourcc and the track index */
	const uint8_t want[] = {0x08, 0,   0,   9,   0,   0x04, 0xd2, 0,    0, 0, 0, 0x95,
				0x00, 'm', 'p', '4', 'a', 2,    0x12, 0x10, 0, 0, 0, 20};
	uint8_t *out = NULL;
	size_t size = 0;

	flv_packet_audio_start(&packet, AUDIO_CODEC_AAC, &out, &size, 2);
	assert_int_equal(size, sizeof(want));
	assert_memory_equal(out, want, sizeof(want));
	bfree(out);
}

static void test_empty_audio_packet(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0x21};
	uint8_t garbage;
	uint8_t *out;
	size_t size;

	/* NULL data on a secondary track */
	struct encoder_packet packet = audio_packet(NULL, 0);
	out = &garbage;
	size = 99;
	flv_packet_audio_frames(&packet, AUDIO_CODEC_AAC, 0, &out, &size, 1);
	assert_null(out);
	assert_int_equal(size, 0);
	bfree(out);

	/* data with size 0, header path */
	packet = audio_packet(payload, 0);
	out = &garbage;
	size = 99;
	flv_packet_audio_start(&packet, AUDIO_CODEC_AAC, &out, &size, 0);
	assert_null(out);
	assert_int_equal(size, 0);
	bfree(out);
}

/* onMetaData of an encoder with a frame rate divisor (Enhanced Broadcasting
 * sets one on its lower frame rate tracks): "framerate" must be the rate the
 * encoder gets, not the rate of the main video its video_t is derived from. */

#define VIDEO_ENCODER_ID "test_flv_mux_video_encoder"
#define AUDIO_ENCODER_ID "test_flv_mux_audio_encoder"
#define OUTPUT_ID "test_flv_mux_output"

static const char *stub_name(void *type_data)
{
	UNUSED_PARAMETER(type_data);
	return "flv mux stub";
}

static void *stub_encoder_create(obs_data_t *settings, obs_encoder_t *encoder)
{
	UNUSED_PARAMETER(settings);
	return encoder;
}

static void *stub_output_create(obs_data_t *settings, obs_output_t *output)
{
	UNUSED_PARAMETER(settings);
	return output;
}

static void stub_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static bool stub_encode(void *data, struct encoder_frame *frame, struct encoder_packet *packet, bool *received_packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(frame);
	UNUSED_PARAMETER(packet);
	*received_packet = false;
	return true;
}

static size_t stub_frame_size(void *data)
{
	UNUSED_PARAMETER(data);
	return 1024;
}

static bool stub_start(void *data)
{
	UNUSED_PARAMETER(data);
	return false;
}

static void stub_stop(void *data, uint64_t ts)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(ts);
}

static void stub_packet(void *data, struct encoder_packet *packet)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(packet);
}

static void register_stubs(void)
{
	struct obs_encoder_info video = {
		.id = VIDEO_ENCODER_ID,
		.type = OBS_ENCODER_VIDEO,
		.codec = "h264",
		.get_name = stub_name,
		.create = stub_encoder_create,
		.destroy = stub_destroy,
		.encode = stub_encode,
	};
	struct obs_encoder_info audio = {
		.id = AUDIO_ENCODER_ID,
		.type = OBS_ENCODER_AUDIO,
		.codec = "aac",
		.get_name = stub_name,
		.create = stub_encoder_create,
		.destroy = stub_destroy,
		.encode = stub_encode,
		.get_frame_size = stub_frame_size,
	};
	struct obs_output_info output = {
		.id = OUTPUT_ID,
		.flags = OBS_OUTPUT_AV | OBS_OUTPUT_ENCODED,
		.encoded_video_codecs = "h264",
		.encoded_audio_codecs = "aac",
		.get_name = stub_name,
		.create = stub_output_create,
		.destroy = stub_destroy,
		.start = stub_start,
		.stop = stub_stop,
		.encoded_packet = stub_packet,
	};
	obs_register_encoder(&video);
	obs_register_encoder(&audio);
	obs_register_output(&output);
}

/* The AMF0 number that follows a property name in the tag. */
static double meta_number(const uint8_t *tag, size_t size, const char *name)
{
	size_t len = strlen(name);

	for (size_t i = 0; i + 2 + len + 9 <= size; i++) {
		const uint8_t *p = tag + i;
		if (p[0] != 0 || p[1] != len || memcmp(p + 2, name, len) != 0)
			continue;

		p += 2 + len;
		assert_int_equal(p[0], 0); /* AMF_NUMBER */

		uint64_t bits = 0;
		for (int b = 1; b <= 8; b++)
			bits = (bits << 8) | p[b];

		double value;
		memcpy(&value, &bits, sizeof(value));
		return value;
	}

	fprintf(stderr, "onMetaData has no '%s'\n", name);
	fail();
	return 0.0;
}

static double meta_data_framerate(obs_encoder_t *vencoder, obs_encoder_t *aencoder)
{
	obs_output_t *output = obs_output_create(OUTPUT_ID, "flv mux output", NULL, NULL);
	assert_non_null(output);
	obs_output_set_video_encoder(output, vencoder);
	obs_output_set_audio_encoder(output, aencoder, 0);

	uint8_t *tag = NULL;
	size_t size = 0;
	flv_meta_data(output, &tag, &size, false);
	assert_non_null(tag);
	double framerate = meta_number(tag, size, "framerate");

	bfree(tag);
	obs_output_release(output);
	return framerate;
}

static void test_meta_data_framerate(void **state)
{
	UNUSED_PARAMETER(state);

	if (!obs_startup("en-US", NULL, NULL))
		skip();

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	assert_true(obs_reset_audio(&oai));
	register_stubs();

	struct video_output_info voi = {
		.name = "flv mux video",
		.format = VIDEO_FORMAT_NV12,
		.fps_num = 60000,
		.fps_den = 1001,
		.width = 64,
		.height = 64,
		.cache_size = 4,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
	};
	video_t *video = NULL;
	assert_int_equal(video_output_open(&video, &voi), VIDEO_OUTPUT_SUCCESS);

	obs_encoder_t *vencoder = obs_video_encoder_create(VIDEO_ENCODER_ID, "flv mux venc", NULL, NULL);
	obs_encoder_t *aencoder = obs_audio_encoder_create(AUDIO_ENCODER_ID, "flv mux aenc", NULL, 0, NULL);
	assert_non_null(vencoder);
	assert_non_null(aencoder);
	obs_encoder_set_video(vencoder, video);
	obs_encoder_set_audio(aencoder, obs_get_audio());

	double full = meta_data_framerate(vencoder, aencoder);
	assert_true(obs_encoder_set_frame_rate_divisor(vencoder, 2));
	double half = meta_data_framerate(vencoder, aencoder);

	obs_encoder_release(vencoder);
	obs_encoder_release(aencoder);
	video_output_close(video);
	obs_shutdown();

	assert_double_equal(full, 60000.0 / 1001.0, 0.0001);
	assert_double_equal(half, 30000.0 / 1001.0, 0.0001);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_audio_frames_tag),
		cmocka_unit_test(test_audio_multitrack_start_tag),
		cmocka_unit_test(test_empty_audio_packet),
		cmocka_unit_test(test_meta_data_framerate),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
