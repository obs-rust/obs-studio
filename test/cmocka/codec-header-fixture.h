/* What a video encoder can report as its header data, for the tests of the
 * outputs that write a codec header (#7862). */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

struct header_case {
	const char *name;
	const char *codec;
	const uint8_t *data;
	size_t size;
	const char *file; /* in CODEC_STREAMS_DIR, instead of data */
};

#define H264_SPS 0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50
#define H264_PPS 0x68, 0xeb, 0xe3, 0xcb
#define H264_AUD 0x09, 0x10
#define H264_SEI 0x06, 0x05, 0x02, 0xaa, 0xbb, 0x80
#define LONG_CODE 0, 0, 0, 1
#define SHORT_CODE 0, 0, 1

static const uint8_t h264_long[] = {LONG_CODE, H264_SPS, LONG_CODE, H264_PPS};
static const uint8_t h264_short[] = {SHORT_CODE, H264_SPS, SHORT_CODE, H264_PPS};
static const uint8_t h264_units[] = {LONG_CODE,  H264_AUD, LONG_CODE,  H264_SPS,
				     SHORT_CODE, H264_PPS, SHORT_CODE, H264_SEI};
static const uint8_t h264_avcc[] = {1, 0x64, 0x00, 0x1f, 0xff, 0xe1, 0, 8, H264_SPS, 1, 0, 4, H264_PPS};
static const uint8_t h264_no_pps[] = {LONG_CODE, H264_SPS, LONG_CODE, H264_SEI};
static const uint8_t h264_no_sps[] = {LONG_CODE, H264_AUD, LONG_CODE, H264_PPS};
static const uint8_t h264_cut[] = {LONG_CODE, 0x67};

/* clang-format off */
#define HEVC_VPS 0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, \
		 0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x90, 0x09
#define HEVC_SPS 0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00, \
		 0x00, 0x03, 0x00, 0x1e, 0xa0, 0x10, 0x20, 0x20, 0x59, 0x65, 0x64, 0x92, 0x4c, 0xaf, \
		 0x01, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x40
/* clang-format on */
#define HEVC_PPS 0x44, 0x01, 0xc1, 0x72, 0xb4, 0x22, 0x40
#define HEVC_AUD 0x46, 0x01, 0x10
#define HEVC_SEI 0x4e, 0x01, 0x05, 0x01, 0xaa, 0x80

static const uint8_t hevc_long[] = {LONG_CODE, HEVC_VPS, LONG_CODE, HEVC_SPS, LONG_CODE, HEVC_PPS};
static const uint8_t hevc_short[] = {SHORT_CODE, HEVC_VPS, SHORT_CODE, HEVC_SPS, SHORT_CODE, HEVC_PPS};
static const uint8_t hevc_units[] = {LONG_CODE, HEVC_AUD,   LONG_CODE, HEVC_VPS,   SHORT_CODE,
				     HEVC_SPS,  SHORT_CODE, HEVC_PPS,  SHORT_CODE, HEVC_SEI};
/* already a record, with an array for each parameter set */
static const uint8_t hevc_hvcc[] = {1,        0x01, 0x60, 0,    0,    0,  0x90,     0,    0, 0,    0, 0, 0x1e,    0xf0,
				    0,        0xfc, 0xfd, 0xf8, 0xf8, 0,  0,        0x0f, 3, 0xa0, 0, 1, 0,       24,
				    HEVC_VPS, 0xa1, 0,    1,    0,    42, HEVC_SPS, 0xa2, 0, 1,    0, 7, HEVC_PPS};
static const uint8_t hevc_no_pps[] = {LONG_CODE, HEVC_VPS, LONG_CODE, HEVC_SPS};
static const uint8_t hevc_no_vps[] = {LONG_CODE, HEVC_SPS, LONG_CODE, HEVC_PPS, LONG_CODE, HEVC_SEI};

#define AV1_SEQUENCE 0x0a, 0x0a, 0x20, 0x00, 0x00, 0x03, 0x37, 0xff, 0xe6, 0xd7, 0xce, 0x10
#define AV1_DELIMITER 0x12, 0x00
#define AV1_METADATA 0x2a, 0x06, 0x01, 0x03, 0xe8, 0x01, 0x90, 0x80

static const uint8_t av1_sequence[] = {AV1_SEQUENCE};
static const uint8_t av1_units[] = {AV1_DELIMITER, AV1_METADATA, AV1_SEQUENCE};
static const uint8_t av1_record[] = {0x81, 0x20, 0x00, 0x00, AV1_SEQUENCE};
static const uint8_t av1_no_sequence[] = {AV1_DELIMITER, AV1_METADATA};

#define DATA(bytes) .data = (bytes), .size = sizeof(bytes)

/* All of these gave a header before #7862 and have to do so. */
static const struct header_case usable_headers[] = {
	{.name = "4-byte start codes", .codec = "h264", DATA(h264_long)},
	{.name = "3-byte start codes", .codec = "h264", DATA(h264_short)},
	{.name = "with AUD and SEI", .codec = "h264", DATA(h264_units)},
	{.name = "avcC", .codec = "h264", DATA(h264_avcc)},
	{.name = "x264", .codec = "h264", .file = "x264_main.h264"},
#ifdef ENABLE_HEVC
	{.name = "4-byte start codes", .codec = "hevc", DATA(hevc_long)},
	{.name = "3-byte start codes", .codec = "hevc", DATA(hevc_short)},
	{.name = "with AUD and SEI", .codec = "hevc", DATA(hevc_units)},
	{.name = "hvcC", .codec = "hevc", DATA(hevc_hvcc)},
	{.name = "x265", .codec = "hevc", .file = "x265_main.hevc"},
	{.name = "x265 HDR10", .codec = "hevc", .file = "x265_hrd_hdr10.hevc"},
	{.name = "x265 4:4:4", .codec = "hevc", .file = "x265_444_scaling.hevc"},
	{.name = "Kvazaar", .codec = "hevc", .file = "kvazaar_tiles.hevc"},
#endif
	{.name = "sequence header", .codec = "av1", DATA(av1_sequence)},
	{.name = "with delimiter and metadata", .codec = "av1", DATA(av1_units)},
	{.name = "av1C", .codec = "av1", DATA(av1_record)},
	{.name = "SVT-AV1", .codec = "av1", .file = "svt_main.obu"},
	{.name = "rav1e HDR", .codec = "av1", .file = "rav1e_hdr.obu"},
	{.name = "libaom 4:4:4", .codec = "av1", .file = "aom_high_444_10.obu"},
	{.name = "libaom 4:2:2", .codec = "av1", .file = "aom_pro_422_12.obu"},
	{.name = "libaom monochrome", .codec = "av1", .file = "aom_mono.obu"},
	{.name = "libaom still", .codec = "av1", .file = "aom_srgb_still.obu"},
};

/* Data from which no header can be built. */
static const struct header_case unusable_headers[] = {
	{.name = "no PPS", .codec = "h264", DATA(h264_no_pps)},
	{.name = "no SPS", .codec = "h264", DATA(h264_no_sps)},
	{.name = "5 bytes", .codec = "h264", DATA(h264_cut)},
#ifdef ENABLE_HEVC
	{.name = "no PPS", .codec = "hevc", DATA(hevc_no_pps)},
	{.name = "no VPS", .codec = "hevc", DATA(hevc_no_vps)},
#endif
	{.name = "no sequence header", .codec = "av1", DATA(av1_no_sequence)},
};

#undef DATA

#define CASES(list) (sizeof(list) / sizeof((list)[0]))

/* The case's data; that of a file stays valid until the next call. */
static const uint8_t *header_data(const struct header_case *c, size_t *size)
{
	static uint8_t bytes[16384];
	char path[1024];

	*size = c->size;
	if (!c->file) {
		return c->data;
	}

	snprintf(path, sizeof(path), "%s/%s", CODEC_STREAMS_DIR, c->file);
	FILE *file = fopen(path, "rb");
	*size = file ? fread(bytes, 1, sizeof(bytes), file) : 0;
	if (file) {
		fclose(file);
	}
	assert_true(*size > 0 && *size < sizeof(bytes));
	return bytes;
}

#define FRAME_MARK "\xa5MARKED\x5a"

/* A key frame of `codec`, as an encoder gives it, with FRAME_MARK in it. */
static size_t marked_frame(const char *codec, uint8_t out[32])
{
	static const uint8_t h264[] = {LONG_CODE, 0x65};
	static const uint8_t hevc[] = {LONG_CODE, 0x26, 0x01};
	static const uint8_t av1[] = {0x32, 8};
	const bool is_h264 = strcmp(codec, "h264") == 0, is_hevc = strcmp(codec, "hevc") == 0;
	const uint8_t *head = is_h264 ? h264 : is_hevc ? hevc : av1;
	const size_t size = is_h264 ? sizeof(h264) : is_hevc ? sizeof(hevc) : sizeof(av1);

	memcpy(out, head, size);
	memcpy(out + size, FRAME_MARK, 8);
	return size + 8;
}

static bool contains(const uint8_t *data, size_t size, const void *what, size_t what_size)
{
	for (size_t i = 0; i + what_size <= size; i++) {
		if (memcmp(data + i, what, what_size) == 0) {
			return true;
		}
	}
	return false;
}
