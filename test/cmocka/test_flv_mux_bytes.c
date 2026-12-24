#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include "flv-mux.h"

/* The bytes plugins/obs-outputs/flv-mux.c.h writes, as the C had them before
 * the Rust port (#7692): what test_flv_mux.c leaves out. Cases named "odd" are
 * characterized, not endorsed. */

static struct encoder_packet make_packet(enum obs_encoder_type type, uint8_t *data, size_t size)
{
	struct encoder_packet packet = {0};
	packet.type = type;
	packet.timebase_num = 1;
	packet.timebase_den = 1000;
	packet.data = data;
	packet.size = size;
	return packet;
}

/* Checks the tag and frees it. */
static void check(uint8_t *out, size_t size, const uint8_t *want, size_t want_size)
{
	assert_int_equal(size, want_size);
	assert_memory_equal(out, want, want_size);
	bfree(out);
}

#define CHECK(out, size, ...)                                   \
	do {                                                    \
		const uint8_t want_[] = {__VA_ARGS__};          \
		check((out), (size), want_, sizeof(want_));     \
	} while (0)

static void test_legacy_video(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0xaa, 0xbb, 0xcc};
	struct encoder_packet packet = make_packet(OBS_ENCODER_VIDEO, payload, sizeof(payload));
	uint8_t *out;
	size_t size;

	/* sequence header: 0x17, AVCPacketType 0 */
	packet.keyframe = true;
	flv_packet_mux(&packet, 0, &out, &size, true);
	CHECK(out, size, 9, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0x17, 0, 0, 0, 0, 0xaa, 0xbb, 0xcc, 0, 0, 0, 19);

	/* keyframe: dts 0x1234 less the offset 0x34, composition time 0x21 */
	packet.dts = 0x1234;
	packet.pts = 0x1255;
	flv_packet_mux(&packet, 0x34, &out, &size, false);
	CHECK(out, size, 9, 0, 0, 8, 0, 0x12, 0, 0, 0, 0, 0, 0x17, 1, 0, 0, 0x21, 0xaa, 0xbb, 0xcc, 0, 0, 0, 19);

	/* inter frame, with a presentation time before the decoding time */
	packet.keyframe = false;
	packet.pts = 0x1233;
	flv_packet_mux(&packet, 0, &out, &size, false);
	CHECK(out, size, 9, 0, 0, 8, 0, 0x12, 0x34, 0, 0, 0, 0, 0x27, 1, 0xff, 0xff, 0xff, 0xaa, 0xbb, 0xcc, 0, 0, 0,
	      19);
}

static void test_legacy_audio(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0x21, 0x10};
	struct encoder_packet packet = make_packet(OBS_ENCODER_AUDIO, payload, sizeof(payload));
	uint8_t *out;
	size_t size;

	packet.dts = 5;
	flv_packet_mux(&packet, 0, &out, &size, true);
	CHECK(out, size, 8, 0, 0, 4, 0, 0, 5, 0, 0, 0, 0, 0xaf, 0, 0x21, 0x10, 0, 0, 0, 15);
	flv_packet_mux(&packet, 2, &out, &size, false);
	CHECK(out, size, 8, 0, 0, 4, 0, 0, 3, 0, 0, 0, 0, 0xaf, 1, 0x21, 0x10, 0, 0, 0, 15);
}

static void test_legacy_empty_packet(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {1};
	const enum obs_encoder_type types[] = {OBS_ENCODER_VIDEO, OBS_ENCODER_AUDIO};

	for (size_t i = 0; i < 2; i++) {
		struct encoder_packet packet = make_packet(types[i], NULL, 7);
		uint8_t *out = payload;
		size_t size = 99;
		flv_packet_mux(&packet, 0, &out, &size, false);
		assert_null(out);
		assert_int_equal(size, 0);

		packet = make_packet(types[i], payload, 0);
		out = payload;
		size = 99;
		flv_packet_mux(&packet, 0, &out, &size, true);
		assert_null(out);
		assert_int_equal(size, 0);
	}
}

/* Bits 24 to 30 of the time go in the extended byte; bit 31 is dropped, so a
 * negative time (odd) reads back as a large positive one. */
static void test_timestamps(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0x55};
	struct encoder_packet packet = make_packet(OBS_ENCODER_AUDIO, payload, sizeof(payload));
	uint8_t *out;
	size_t size;

	packet.dts = 0x12345678;
	flv_packet_mux(&packet, 0, &out, &size, false);
	CHECK(out, size, 8, 0, 0, 3, 0x34, 0x56, 0x78, 0x12, 0, 0, 0, 0xaf, 1, 0x55, 0, 0, 0, 14);
	flv_packet_audio_frames(&packet, AUDIO_CODEC_AAC, 0, &out, &size, 0);
	CHECK(out, size, 8, 0, 0, 6, 0x34, 0x56, 0x78, 0x12, 0, 0, 0, 0x91, 'm', 'p', '4', 'a', 0x55, 0, 0, 0, 17);

	packet.dts = 1;
	flv_packet_mux(&packet, 3, &out, &size, false);
	CHECK(out, size, 8, 0, 0, 3, 0xff, 0xff, 0xfe, 0x7f, 0, 0, 0, 0xaf, 1, 0x55, 0, 0, 0, 14);
	packet.type = OBS_ENCODER_VIDEO;
	flv_packet_frames(&packet, CODEC_AV1, 3, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 6, 0xff, 0xff, 0xfe, 0x7f, 0, 0, 0, 0xa1, 'a', 'v', '0', '1', 0x55, 0, 0, 0, 17);

	/* a 48 kHz time base; the division rounds to zero */
	packet.type = OBS_ENCODER_AUDIO;
	packet.timebase_den = 48000;
	packet.dts = 2047;
	flv_packet_mux(&packet, 0, &out, &size, false);
	CHECK(out, size, 8, 0, 0, 3, 0, 0, 42, 0, 0, 0, 0, 0xaf, 1, 0x55, 0, 0, 0, 14);
	packet.dts = -47;
	flv_packet_mux(&packet, 0, &out, &size, false);
	CHECK(out, size, 8, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0xaf, 1, 0x55, 0, 0, 0, 14);
}

static void test_enhanced_video(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0xaa, 0xbb};
	struct encoder_packet packet = make_packet(OBS_ENCODER_VIDEO, payload, sizeof(payload));
	uint8_t *out;
	size_t size;

	/* sequence start: the time of the packet, no composition time */
	packet.keyframe = true;
	packet.pts = 7;
	packet.dts = 4;
	flv_packet_start(&packet, CODEC_H264, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 7, 0, 0, 4, 0, 0, 0, 0, 0x90, 'a', 'v', 'c', '1', 0xaa, 0xbb, 0, 0, 0, 18);

	/* H.264 frames carry a composition time ... */
	flv_packet_frames(&packet, CODEC_H264, 1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 10, 0, 0, 3, 0, 0, 0, 0, 0x91, 'a', 'v', 'c', '1', 0, 0, 3, 0xaa, 0xbb, 0, 0, 0, 21);

	/* ... unless it is 0: FRAMESX */
	packet.keyframe = false;
	packet.pts = 4;
	flv_packet_frames(&packet, CODEC_H264, 1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 7, 0, 0, 3, 0, 0, 0, 0, 0xa3, 'a', 'v', 'c', '1', 0xaa, 0xbb, 0, 0, 0, 18);

	/* AV1 never does */
	packet.pts = 7;
	flv_packet_frames(&packet, CODEC_AV1, 1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 7, 0, 0, 3, 0, 0, 0, 0, 0xa1, 'a', 'v', '0', '1', 0xaa, 0xbb, 0, 0, 0, 18);

#ifdef ENABLE_HEVC
	flv_packet_frames(&packet, CODEC_HEVC, 1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 10, 0, 0, 3, 0, 0, 0, 0, 0xa1, 'h', 'v', 'c', '1', 0, 0, 3, 0xaa, 0xbb, 0, 0, 0, 21);
#endif

	/* a sequence end has no payload, and still is a tag */
	packet.data = NULL;
	packet.size = 0;
	flv_packet_end(&packet, CODEC_AV1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 5, 0, 0, 4, 0, 0, 0, 0, 0xa2, 'a', 'v', '0', '1', 0, 0, 0, 16);
}

static void test_enhanced_multitrack(void **state)
{
	UNUSED_PARAMETER(state);

	uint8_t payload[] = {0xaa, 0xbb};
	struct encoder_packet packet = make_packet(OBS_ENCODER_VIDEO, payload, sizeof(payload));
	uint8_t *out;
	size_t size;

	packet.keyframe = true;
	packet.pts = 7;
	packet.dts = 4;
	flv_packet_start(&packet, CODEC_AV1, &out, &size, 1);
	CHECK(out, size, 9, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x96, 0, 'a', 'v', '0', '1', 1, 0xaa, 0xbb, 0, 0, 0, 20);
	flv_packet_frames(&packet, CODEC_H264, 0, &out, &size, 2);
	CHECK(out, size, 9, 0, 0, 12, 0, 0, 4, 0, 0, 0, 0, 0x96, 1, 'a', 'v', 'c', '1', 2, 0, 0, 3, 0xaa, 0xbb, 0, 0, 0,
	      23);
	flv_packet_end(&packet, CODEC_H264, &out, &size, 5);
	CHECK(out, size, 9, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x96, 2, 'a', 'v', 'c', '1', 5, 0xaa, 0xbb, 0, 0, 0, 20);

	packet.type = OBS_ENCODER_AUDIO;
	flv_packet_audio_frames(&packet, AUDIO_CODEC_AAC, 1, &out, &size, 3);
	CHECK(out, size, 8, 0, 0, 9, 0, 0, 3, 0, 0, 0, 0, 0x95, 1, 'm', 'p', '4', 'a', 3, 0xaa, 0xbb, 0, 0, 0, 20);

	/* odd: the track index is one byte, so 256 is a multitrack tag for track 0 */
	flv_packet_audio_start(&packet, AUDIO_CODEC_AAC, &out, &size, 256);
	CHECK(out, size, 8, 0, 0, 9, 0, 0, 4, 0, 0, 0, 0, 0x95, 0, 'm', 'p', '4', 'a', 0, 0xaa, 0xbb, 0, 0, 0, 20);
}

/* odd: an enhanced video packet without data has a tag, and its data size
 * counts bytes that are not there */
static void test_enhanced_video_null_data(void **state)
{
	UNUSED_PARAMETER(state);

	struct encoder_packet packet = make_packet(OBS_ENCODER_VIDEO, NULL, 3);
	uint8_t *out;
	size_t size;

	flv_packet_start(&packet, CODEC_AV1, &out, &size, 0);
	CHECK(out, size, 9, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0xa0, 'a', 'v', '0', '1', 0, 0, 0, 16);
}

/* odd: the data size field has 24 bits, so a packet of 16 MiB wraps it. The
 * previous tag size after the tag has 32 bits and is right. */
static void test_data_size_wraps(void **state)
{
	UNUSED_PARAMETER(state);

	const size_t payload_size = 0x1000000;
	uint8_t *payload = bzalloc(payload_size);
	struct encoder_packet packet = make_packet(OBS_ENCODER_VIDEO, payload, payload_size);
	uint8_t *out;
	size_t size;

	flv_packet_mux(&packet, 0, &out, &size, false);
	const uint8_t legacy_head[] = {9, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0x27, 1, 0, 0, 0, 0};
	const uint8_t legacy_tail[] = {0, 1, 0, 0, 16};
	assert_int_equal(size, payload_size + 20);
	assert_memory_equal(out, legacy_head, sizeof(legacy_head));
	assert_memory_equal(out + size - sizeof(legacy_tail), legacy_tail, sizeof(legacy_tail));
	bfree(out);

	flv_packet_start(&packet, CODEC_AV1, &out, &size, 0);
	const uint8_t ex_head[] = {9, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0xa0, 'a', 'v', '0', '1', 0};
	assert_int_equal(size, payload_size + 20);
	assert_memory_equal(out, ex_head, sizeof(ex_head));
	assert_memory_equal(out + size - sizeof(legacy_tail), legacy_tail, sizeof(legacy_tail));
	bfree(out);

	bfree(payload);
}

/* ------------------------------------------------------------------------- */
/* AMF0, written from its specification */

struct bytes {
	uint8_t data[1024];
	size_t size;
};

static void put(struct bytes *b, const void *data, size_t size)
{
	assert_true(b->size + size <= sizeof(b->data));
	memcpy(b->data + b->size, data, size);
	b->size += size;
}

static void put_be(struct bytes *b, uint64_t value, size_t size)
{
	while (size--) {
		uint8_t byte = (uint8_t)(value >> (size * 8));
		put(b, &byte, 1);
	}
}

static void put_name(struct bytes *b, const char *name)
{
	put_be(b, strlen(name), 2);
	put(b, name, strlen(name));
}

static void put_number(struct bytes *b, const char *name, double value)
{
	uint64_t bits;
	memcpy(&bits, &value, sizeof(bits));
	put_name(b, name);
	put_be(b, 0, 1);
	put_be(b, bits, 8);
}

static void put_boolean(struct bytes *b, const char *name, bool value)
{
	put_name(b, name);
	put_be(b, 1, 1);
	put_be(b, value, 1);
}

static void color_info(struct bytes *b, double max_luminance, double min_luminance)
{
	put_be(b, 2, 1);
	put_name(b, "colorInfo");
	put_be(b, 3, 1);
	put_name(b, "colorConfig");
	put_be(b, 3, 1);
	put_number(b, "bitDepth", 10.0);
	put_number(b, "colorPrimaries", 9.0);
	put_number(b, "transferCharacteristics", 16.0);
	put_number(b, "matrixCoefficients", 2.0);
	put_be(b, 9, 3);
	if (max_luminance != 0.0) {
		put_name(b, "hdrMdcv");
		put_be(b, 3, 1);
		put_number(b, "maxLuminance", max_luminance);
		put_number(b, "minLuminance", min_luminance);
		put_be(b, 9, 3);
	}
	put_be(b, 9, 3);
}

static void metadata_case(enum video_id_t codec, const char *fourcc, int min_luminance, int max_luminance, size_t idx)
{
	struct bytes body = {0};
	struct bytes want = {0};
	uint8_t *out;
	size_t size;

	color_info(&body, max_luminance, min_luminance);

	put_be(&want, 9, 1);
	put_be(&want, body.size + (idx ? 7 : 5), 3);
	put_be(&want, 0, 7);
	if (idx) {
		put_be(&want, 0x86, 1);
		put_be(&want, 4, 1);
		put(&want, fourcc, 4);
		put_be(&want, idx, 1);
	} else {
		put_be(&want, 0x84, 1);
		put(&want, fourcc, 4);
	}
	put(&want, body.data, body.size);
	put_be(&want, want.size, 4);

	flv_packet_metadata(codec, &out, &size, 10, 9, 16, 2, min_luminance, max_luminance, idx);
	check(out, size, want.data, want.size);
}

static void test_metadata_tag(void **state)
{
	UNUSED_PARAMETER(state);

	metadata_case(CODEC_AV1, "av01", 0, 1000, 0);
	metadata_case(CODEC_H264, "avc1", 0, 1000, 3);
	/* no mastering display without a maximum; a minimum alone is ignored */
	metadata_case(CODEC_AV1, "av01", 5, 0, 0);
	metadata_case(CODEC_AV1, "av01", -1, -2, 1);
#ifdef ENABLE_HEVC
	metadata_case(CODEC_HEVC, "hvc1", 1, 400, 0);
#endif
}

static void test_write_file_info(void **state)
{
	UNUSED_PARAMETER(state);

	/* in the working directory: every host can write there */
	const char *path = "test_flv_mux_bytes.flv";
	struct bytes want = {0};
	uint8_t filler[128];
	uint8_t got[sizeof(filler)];

	memset(filler, 0xee, sizeof(filler));
	FILE *file = fopen(path, "wb+");
	assert_non_null(file);
	assert_int_equal(fwrite(filler, 1, sizeof(filler), file), sizeof(filler));

	write_file_info(file, 12345, 0x123456789LL);

	put(&want, filler, 58);
	put_number(&want, "duration", 12.345);
	put_number(&want, "fileSize", 4886718345.0);
	put(&want, filler, sizeof(filler) - want.size);

	assert_int_equal(fseek(file, 0, SEEK_SET), 0);
	assert_int_equal(fread(got, 1, sizeof(got), file), sizeof(got));
	fclose(file);
	remove(path);
	assert_memory_equal(got, want.data, sizeof(got));
}

/* ------------------------------------------------------------------------- */
/* onMetaData, whole */

#define AUDIO_ENCODER_ID "test_flv_mux_bytes_audio_encoder"
#define OUTPUT_ID "test_flv_mux_bytes_output"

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

static const struct {
	const char *codec;
	double id;
} codecs[] = {
	{"h264", 7.0},
	{"av1", 1635135537.0},
#ifdef ENABLE_HEVC
	{"hevc", 1752589105.0},
#endif
};

static void register_stubs(void)
{
	/* one video encoder type per codec, named after it */
	for (size_t i = 0; i < sizeof(codecs) / sizeof(codecs[0]); i++) {
		struct obs_encoder_info video = {
			.id = codecs[i].codec,
			.type = OBS_ENCODER_VIDEO,
			.codec = codecs[i].codec,
			.get_name = stub_name,
			.create = stub_encoder_create,
			.destroy = stub_destroy,
			.encode = stub_encode,
		};
		obs_register_encoder(&video);
	}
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
		.encoded_video_codecs = "h264;av1;hevc",
		.encoded_audio_codecs = "aac",
		.get_name = stub_name,
		.create = stub_output_create,
		.destroy = stub_destroy,
		.start = stub_start,
		.stop = stub_stop,
		.encoded_packet = stub_packet,
	};
	obs_register_encoder(&audio);
	obs_register_output(&output);
}

/* What flv_meta_data() must write; the FLV file header first if `header`. */
static void want_meta_data(struct bytes *want, double codec_id, int channels, bool header)
{
	struct bytes body = {0};
	char encoder[256];

	put_be(&body, 2, 1);
	put_name(&body, "@setDataFrame");
	put_be(&body, 2, 1);
	put_name(&body, "onMetaData");
	put_be(&body, 8, 1); /* ECMA array */
	put_be(&body, 20, 4);
	put_number(&body, "duration", 0.0);
	put_number(&body, "fileSize", 0.0);
	put_number(&body, "width", 64.0);
	put_number(&body, "height", 48.0);
	put_number(&body, "videocodecid", codec_id);
	put_number(&body, "videodatarate", 2500.0);
	put_number(&body, "framerate", 30.0);
	put_number(&body, "audiocodecid", 10.0);
	put_number(&body, "audiodatarate", 160.0);
	put_number(&body, "audiosamplerate", 48000.0);
	put_number(&body, "audiosamplesize", 16.0);
	put_number(&body, "audiochannels", channels);
	put_boolean(&body, "stereo", channels == 2);
	put_boolean(&body, "2.1", channels == 3);
	/* odd: four channels are both 3.1 and 4.0 */
	put_boolean(&body, "3.1", channels == 4);
	put_boolean(&body, "4.0", channels == 4);
	put_boolean(&body, "4.1", channels == 5);
	put_boolean(&body, "5.1", channels == 6);
	put_boolean(&body, "7.1", channels == 8);
	snprintf(encoder, sizeof(encoder), "obs-output module (libobs version %s)", obs_get_version_string());
	put_name(&body, "encoder");
	put_be(&body, 2, 1);
	put_name(&body, encoder);
	put_be(&body, 9, 3);

	if (header) {
		put(want, "FLV\x01\x05", 5);
		put_be(want, 9, 4);
		put_be(want, 0, 4);
	}
	put_be(want, 18, 1);
	put_be(want, body.size, 3);
	put_be(want, 0, 7);
	put(want, body.data, body.size);
	put_be(want, body.size + 11, 4);
}

static void meta_data_case(video_t *video, size_t codec, int channels)
{
	/* an encoder keeps a reference, so each needs its own settings */
	obs_data_t *video_settings = obs_data_create();
	obs_data_t *audio_settings = obs_data_create();
	obs_data_set_int(video_settings, "bitrate", 2500);
	obs_data_set_int(audio_settings, "bitrate", 160);
	obs_encoder_t *vencoder = obs_video_encoder_create(codecs[codec].codec, "flv venc", video_settings, NULL);
	obs_encoder_t *aencoder = obs_audio_encoder_create(AUDIO_ENCODER_ID, "flv aenc", audio_settings, 0, NULL);
	obs_output_t *output = obs_output_create(OUTPUT_ID, "flv output", NULL, NULL);
	obs_data_release(video_settings);
	obs_data_release(audio_settings);
	assert_non_null(vencoder);
	assert_non_null(aencoder);
	assert_non_null(output);
	obs_encoder_set_video(vencoder, video);
	obs_encoder_set_audio(aencoder, obs_get_audio());
	obs_output_set_video_encoder(output, vencoder);
	obs_output_set_audio_encoder(output, aencoder, 0);

	for (int header = 0; header < 2; header++) {
		struct bytes want = {0};
		uint8_t *out;
		size_t size;

		want_meta_data(&want, codecs[codec].id, channels, header);
		flv_meta_data(output, &out, &size, header);
		check(out, size, want.data, want.size);
	}

	obs_output_release(output);
	obs_encoder_release(aencoder);
	obs_encoder_release(vencoder);
}

static void meta_data_session(enum speaker_layout speakers, int channels)
{
	assert_true(obs_startup("en-US", NULL, NULL));

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = speakers};
	assert_true(obs_reset_audio(&oai));
	register_stubs();

	struct video_output_info voi = {
		.name = "flv mux video",
		.format = VIDEO_FORMAT_NV12,
		.fps_num = 30,
		.fps_den = 1,
		.width = 64,
		.height = 48,
		.cache_size = 4,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
	};
	video_t *video = NULL;
	assert_int_equal(video_output_open(&video, &voi), VIDEO_OUTPUT_SUCCESS);

	for (size_t i = 0; i < sizeof(codecs) / sizeof(codecs[0]); i++)
		meta_data_case(video, i, channels);

	video_output_close(video);
	obs_shutdown();
}

static void test_meta_data(void **state)
{
	UNUSED_PARAMETER(state);

	meta_data_session(SPEAKERS_STEREO, 2);
	meta_data_session(SPEAKERS_4POINT0, 4);
	meta_data_session(SPEAKERS_7POINT1, 8);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_legacy_video),
		cmocka_unit_test(test_legacy_audio),
		cmocka_unit_test(test_legacy_empty_packet),
		cmocka_unit_test(test_timestamps),
		cmocka_unit_test(test_enhanced_video),
		cmocka_unit_test(test_enhanced_multitrack),
		cmocka_unit_test(test_enhanced_video_null_data),
		cmocka_unit_test(test_data_size_wraps),
		cmocka_unit_test(test_metadata_tag),
		cmocka_unit_test(test_write_file_info),
		cmocka_unit_test(test_meta_data),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
