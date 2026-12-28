#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>
#include "rtmp-av1.h"
#ifdef ENABLE_HEVC
#include "rtmp-hevc.h"
#endif

/* The bytes plugins/obs-outputs/rtmp-hevc.c.h and rtmp-av1.c.h write, as the C
 * had them before the Rust port (#7692): the codec headers and AV1 packets of
 * the FLV, RTMP and MP4 outputs. Cases named "odd" are characterized, not
 * endorsed. */

struct buffer {
	uint8_t data[8192];
	size_t size;
};

static void append(struct buffer *b, const void *data, size_t size)
{
	assert_true(b->size + size <= sizeof(b->data));
	memcpy(b->data + b->size, data, size);
	b->size += size;
}

#define APPEND(b, array) append((b), (array), sizeof(array))

typedef size_t (*parse_header_t)(uint8_t **header, const uint8_t *data, size_t size);

/* Checks the header and frees it. */
static void check_header(parse_header_t parse, const struct buffer *in, const void *want, size_t want_size)
{
	uint8_t *header = NULL;

	assert_int_equal(parse(&header, in->data, in->size), want_size);
	assert_non_null(header);
	assert_ptr_not_equal(header, in->data);
	assert_memory_equal(header, want, want_size);
	bfree(header);
}

/* No header: the result is `want_size` and the caller's pointer stays. */
static void check_no_header(parse_header_t parse, const struct buffer *in, size_t want_size)
{
	uint8_t untouched;
	uint8_t *header = &untouched;

	assert_int_equal(parse(&header, in->data, in->size), want_size);
	assert_ptr_equal(header, &untouched);
}

#ifdef ENABLE_HEVC

/* x265, main profile, 128x128 at 30 fps */
static const uint8_t vps[] = {0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00,
			      0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x90, 0x09};
static const uint8_t sps[] = {0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00, 0x03, 0x00,
			      0x00, 0x03, 0x00, 0x1e, 0xa0, 0x10, 0x20, 0x20, 0x59, 0x65, 0x64, 0x92, 0x4c, 0xaf,
			      0x01, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x40};
static const uint8_t pps[] = {0x44, 0x01, 0xc1, 0x72, 0xb4, 0x22, 0x40};
static const uint8_t prefix_sei[] = {0x4e, 0x01, 0x05, 0x01, 0xaa, 0x80};
static const uint8_t suffix_sei[] = {0x50, 0x01, 0x05, 0x01, 0xbb, 0x80};

static const uint8_t record_fields[] = {0x01, 0x01, 0x60, 0x00, 0x00, 0x00, 0x90, 0x00, 0x00, 0x00, 0x00,
					0x00, 0x1e, 0xf0, 0x00, 0xfc, 0xfd, 0xf8, 0xf8, 0x00, 0x00, 0x0f};

static void add_unit(struct buffer *b, const uint8_t *unit, size_t size)
{
	static const uint8_t start_code[] = {0, 0, 0, 1};
	APPEND(b, start_code);
	append(b, unit, size);
}

#define UNIT(b, unit) add_unit((b), (unit), sizeof(unit))

/* `count` units of one type in a record */
static void add_array(struct buffer *b, uint8_t type, const uint8_t *unit, size_t size, uint8_t count)
{
	const uint8_t head[] = {type, 0, count};
	APPEND(b, head);
	for (uint8_t i = 0; i < count; i++) {
		const uint8_t unit_size[] = {(uint8_t)(size >> 8), (uint8_t)size};
		APPEND(b, unit_size);
		append(b, unit, size);
	}
}

#define ARRAY(b, type, unit, count) add_array((b), (type), (unit), sizeof(unit), (count))

static void add_byte(struct buffer *b, uint8_t byte)
{
	append(b, &byte, 1);
}

static void test_hevc_record(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {0};
	struct buffer want = {0};
	UNIT(&in, vps);
	UNIT(&in, sps);
	UNIT(&in, pps);
	APPEND(&want, record_fields);
	add_byte(&want, 3);
	ARRAY(&want, 0xa0, vps, 1);
	ARRAY(&want, 0xa1, sps, 1);
	ARRAY(&want, 0xa2, pps, 1);
	check_header(obs_parse_hevc_header, &in, want.data, want.size);
}

/* The arrays are sorted by type, SEI arrays are not marked complete, and other
 * units are left out. */
static void test_hevc_order(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t access_unit_delimiter[] = {0x46, 0x01, 0x50};
	static const uint8_t slice[] = {0x26, 0x01, 0xaf, 0x12};
	struct buffer in = {0};
	struct buffer want = {0};
	UNIT(&in, access_unit_delimiter);
	UNIT(&in, suffix_sei);
	UNIT(&in, prefix_sei);
	UNIT(&in, pps);
	UNIT(&in, sps);
	UNIT(&in, prefix_sei);
	UNIT(&in, vps);
	UNIT(&in, slice);
	APPEND(&want, record_fields);
	add_byte(&want, 5);
	ARRAY(&want, 0xa0, vps, 1);
	ARRAY(&want, 0xa1, sps, 1);
	ARRAY(&want, 0xa2, pps, 1);
	ARRAY(&want, 39, prefix_sei, 2);
	ARRAY(&want, 40, suffix_sei, 1);
	check_header(obs_parse_hevc_header, &in, want.data, want.size);
}

/* Data without a start code is a record already. */
static void test_hevc_copy(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {0};
	APPEND(&in, record_fields);
	check_header(obs_parse_hevc_header, &in, record_fields, sizeof(record_fields));
	in.size = 1;
	check_header(obs_parse_hevc_header, &in, record_fields, 1);

	in = (struct buffer){.data = {0, 0, 1}, .size = 3};
	check_header(obs_parse_hevc_header, &in, in.data, 3);
}

static void test_hevc_short(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {.data = {0, 0, 1, 0x40, 1}, .size = 4};
	check_no_header(obs_parse_hevc_header, &in, 0);
	in.size = 5;
	check_no_header(obs_parse_hevc_header, &in, 0);
}

/* Odd: without a record, the result is the size of the units with a 4-byte
 * length each, not 0. */
static void test_hevc_missing_set(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {0};
	UNIT(&in, vps);
	UNIT(&in, sps);
	check_no_header(obs_parse_hevc_header, &in, 8 + sizeof(vps) + sizeof(sps));

	in.size = 0;
	UNIT(&in, vps);
	UNIT(&in, pps);
	check_no_header(obs_parse_hevc_header, &in, 8 + sizeof(vps) + sizeof(pps));

	in.size = 0;
	UNIT(&in, sps);
	UNIT(&in, pps);
	check_no_header(obs_parse_hevc_header, &in, 8 + sizeof(sps) + sizeof(pps));
}

static void test_hevc_set_counts(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {0};
	struct buffer want = {0};
	for (size_t i = 0; i < 16; i++) {
		UNIT(&in, vps);
		UNIT(&in, sps);
	}
	for (size_t i = 0; i < 64; i++)
		UNIT(&in, pps);
	APPEND(&want, record_fields);
	add_byte(&want, 3);
	ARRAY(&want, 0xa0, vps, 16);
	ARRAY(&want, 0xa1, sps, 16);
	ARRAY(&want, 0xa2, pps, 64);
	check_header(obs_parse_hevc_header, &in, want.data, want.size);

	const size_t size = in.size;
	UNIT(&in, pps);
	check_no_header(obs_parse_hevc_header, &in, in.size);
	in.size = size;
	UNIT(&in, sps);
	check_no_header(obs_parse_hevc_header, &in, in.size);
	in.size = size;
	UNIT(&in, vps);
	check_no_header(obs_parse_hevc_header, &in, in.size);
}

/* An SPS with 65 short-term reference picture sets; the most is 64. */
static void test_hevc_malformed_sps(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t bad_sps[] = {0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90,
					  0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x5d, 0xa0, 0x10,
					  0x20, 0x20, 0x59, 0x6b, 0x92, 0x4c, 0x00, 0x85, 0x82};
	struct buffer in = {0};
	UNIT(&in, vps);
	UNIT(&in, bad_sps);
	UNIT(&in, pps);
	check_no_header(obs_parse_hevc_header, &in, in.size);
}

#endif

/* ------------------------------------------------------------------------ */

/* SVT-AV1, main profile, 4:2:0, level 2.0 */
static const uint8_t sequence[] = {0x0a, 0x0a, 0x00, 0x00, 0x00, 0x03, 0x37, 0xff, 0xe2, 0x57, 0xc8, 0x02};
static const uint8_t sequence_record[] = {0x81, 0x00, 0x0c, 0x00, 0x0a, 0x0a, 0x00, 0x00,
					  0x00, 0x03, 0x37, 0xff, 0xe2, 0x57, 0xc8, 0x02};
static const uint8_t delimiter[] = {0x12, 0x00};

static void test_av1_record(void **state)
{
	UNUSED_PARAMETER(state);

	/* rav1e 4:2:0 10-bit HDR, libaom 4:4:4 10-bit, 4:2:2 12-bit,
	 * monochrome and an sRGB still picture */
	static const uint8_t sequences[][15] = {
		{0x0a, 0x0d, 0x00, 0x00, 0x00, 0xf9, 0x9b, 0xff, 0xf1, 0x08, 0x55, 0x40, 0x80, 0x82, 0x45},
		{0x0a, 0x0a, 0x20, 0x00, 0x00, 0x03, 0x37, 0xff, 0xe6, 0xd7, 0xce, 0x10},
		{0x0a, 0x0a, 0x40, 0x00, 0x00, 0x03, 0x37, 0xff, 0xe6, 0xd7, 0xcf, 0x11},
		{0x0a, 0x0a, 0x00, 0x00, 0x00, 0x03, 0x37, 0xff, 0xe6, 0xd7, 0xcd, 0x50},
		{0x0a, 0x09, 0x38, 0x19, 0xbf, 0xff, 0x6d, 0x01, 0x0d, 0x00, 0x20},
	};
	static const uint8_t records[][4] = {
		{0x81, 0x1f, 0x4c, 0x00}, {0x81, 0x20, 0x40, 0x00}, {0x81, 0x40, 0x68, 0x00},
		{0x81, 0x00, 0x1c, 0x00}, {0x81, 0x20, 0x00, 0x00},
	};
	struct buffer in = {0};
	APPEND(&in, sequence);
	check_header(obs_parse_av1_header, &in, sequence_record, sizeof(sequence_record));

	for (size_t i = 0; i < sizeof(records) / sizeof(records[0]); i++) {
		struct buffer want = {0};
		in.size = 0;
		APPEND(&in, delimiter);
		append(&in, sequences[i], 2 + (size_t)sequences[i][1]);
		APPEND(&want, records[i]);
		append(&want, sequences[i], 2 + (size_t)sequences[i][1]);
		check_header(obs_parse_av1_header, &in, want.data, want.size);
	}
}

/* The last metadata OBU goes behind the sequence header, wherever it was. */
static void test_av1_metadata(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t first[] = {0x2a, 0x02, 0x01, 0xaa};
	static const uint8_t last[] = {0x2a, 0x83, 0x00, 0x02, 0xbb, 0x80}; /* a longer size field */
	struct buffer in = {0};
	struct buffer want = {0};
	APPEND(&in, first);
	APPEND(&in, sequence);
	APPEND(&in, last);
	APPEND(&want, sequence_record);
	APPEND(&want, last);
	check_header(obs_parse_av1_header, &in, want.data, want.size);
}

/* A version 1 record is copied. */
static void test_av1_copy(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {0};
	APPEND(&in, sequence_record);
	check_header(obs_parse_av1_header, &in, sequence_record, sizeof(sequence_record));
	in.size = 4;
	check_header(obs_parse_av1_header, &in, sequence_record, 4);
	in.size = 3;
	check_no_header(obs_parse_av1_header, &in, 0);
	in.size = 4;
	in.data[0] = 0x82; /* version 2 */
	check_no_header(obs_parse_av1_header, &in, 0);
}

static void test_av1_invalid(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t frame[] = {0x32, 0x01, 0x10};
	static const uint8_t cut[] = {0x32, 0x05, 0x00};
	static const uint8_t forbidden[] = {0xb2, 0x00};
	static const uint8_t empty_metadata[] = {0x2a, 0x00};
	struct buffer in = {0};

	/* no sequence header, then two */
	APPEND(&in, frame);
	check_no_header(obs_parse_av1_header, &in, 0);
	APPEND(&in, sequence);
	APPEND(&in, sequence);
	check_no_header(obs_parse_av1_header, &in, 0);

	in.size = 0;
	APPEND(&in, sequence);
	APPEND(&in, cut);
	check_no_header(obs_parse_av1_header, &in, 0);

	in.size = 0;
	APPEND(&in, sequence);
	APPEND(&in, forbidden);
	check_no_header(obs_parse_av1_header, &in, 0);

	in.size = 0;
	APPEND(&in, sequence);
	APPEND(&in, empty_metadata);
	check_no_header(obs_parse_av1_header, &in, 0);

	/* the trailing bit one bit late: a bit is left over */
	in.size = 0;
	APPEND(&in, sequence);
	in.data[in.size - 1] = 0x01;
	check_no_header(obs_parse_av1_header, &in, 0);
}

static struct encoder_packet video_packet(struct buffer *b)
{
	return (struct encoder_packet){
		.data = b->data,
		.size = b->size,
		.pts = 11,
		.dts = -7,
		.timebase_num = 1,
		.timebase_den = 60,
		.type = OBS_ENCODER_VIDEO,
		.dts_usec = 1234,
		.sys_dts_usec = 5678,
		.drop_priority = 42,
		.track_idx = 3,
		.encoder = (obs_encoder_t *)b,
	};
}

/* The temporal delimiter, the redundant frame header and the tile list are
 * dropped. The packet has its own data with one reference; the times, the track
 * and the encoder are the source's. */
static void test_av1_packet(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t redundant[] = {0x3a, 0x01, 0x10};
	static const uint8_t tile_list[] = {0x42, 0x02, 0x01, 0x02};
	static const uint8_t frame[] = {0x32, 0x03, 0x10, 0xaa, 0xbb};
	struct buffer in = {0};
	struct buffer want = {0};
	APPEND(&in, delimiter);
	APPEND(&in, sequence);
	APPEND(&in, redundant);
	APPEND(&in, frame);
	APPEND(&in, tile_list);
	APPEND(&want, sequence);
	APPEND(&want, frame);

	const struct encoder_packet src = video_packet(&in);
	struct encoder_packet out;
	struct encoder_packet ref;
	obs_parse_av1_packet(&out, &src);
	assert_int_equal(out.size, want.size);
	assert_memory_equal(out.data, want.data, want.size);
	assert_true(out.keyframe);
	assert_int_equal(out.priority, 3);
	assert_int_equal(out.drop_priority, 3);
	assert_int_equal(out.pts, 11);
	assert_int_equal(out.dts, -7);
	assert_int_equal(out.timebase_num, 1);
	assert_int_equal(out.timebase_den, 60);
	assert_int_equal(out.type, OBS_ENCODER_VIDEO);
	assert_int_equal(out.dts_usec, 1234);
	assert_int_equal(out.sys_dts_usec, 5678);
	assert_int_equal(out.track_idx, 3);
	assert_ptr_equal(out.encoder, src.encoder);

	const long allocations = bnum_allocs();
	obs_encoder_packet_ref(&ref, &out);
	obs_encoder_packet_release(&out);
	assert_int_equal(bnum_allocs(), allocations);
	assert_memory_equal(ref.data, want.data, want.size);
	obs_encoder_packet_release(&ref);
	assert_int_equal(bnum_allocs(), allocations - 1);
}

static void check_rating(const uint8_t *data, size_t size, bool keyframe, int priority)
{
	struct buffer in = {0};
	append(&in, data, size);

	const struct encoder_packet src = video_packet(&in);
	struct encoder_packet out;
	obs_parse_av1_packet(&out, &src);
	assert_int_equal(out.size, size);
	assert_memory_equal(out.data, data, size);
	assert_int_equal(out.keyframe, keyframe);
	assert_int_equal(out.priority, priority);
	assert_int_equal(out.drop_priority, priority);
	obs_encoder_packet_release(&out);
}

static void test_av1_priority(void **state)
{
	UNUSED_PARAMETER(state);

	/* show_existing_frame, frame_type, show_frame */
	static const struct {
		uint8_t byte;
		bool keyframe;
		int priority;
	} frames[] = {
		{0x00, true, 3},  {0x10, true, 3},  {0x20, false, 2}, {0x30, false, 1}, {0x40, false, 3},
		{0x50, false, 3}, {0x60, false, 2}, {0x70, false, 2}, {0x80, false, 0}, {0xff, false, 0},
	};

	for (size_t i = 0; i < sizeof(frames) / sizeof(frames[0]); i++) {
		const uint8_t frame[] = {0x32, 0x02, frames[i].byte, 0xff};
		const uint8_t frame_header[] = {0x1a, 0x01, frames[i].byte};
		const uint8_t tile_group[] = {0x22, 0x01, frames[i].byte};
		check_rating(frame, sizeof(frame), frames[i].keyframe, frames[i].priority);
		check_rating(frame_header, sizeof(frame_header), frames[i].keyframe, frames[i].priority);
		check_rating(tile_group, sizeof(tile_group), false, 0);
	}

	/* the first rated frame decides */
	static const uint8_t two[] = {0x32, 0x01, 0x30, 0x32, 0x01, 0x10};
	check_rating(two, sizeof(two), false, 1);
	/* odd: a frame without a payload is rated by the byte behind it */
	static const uint8_t empty[] = {0x32, 0x00, 0x22, 0x01, 0xff};
	check_rating(empty, sizeof(empty), false, 2);
}

/* Odd: a priority from the encoder stays, and then a key frame does not set
 * keyframe either. */
static void test_av1_encoder_priority(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {.data = {0x32, 0x01, 0x10}, .size = 3};
	struct encoder_packet src = video_packet(&in);
	struct encoder_packet out;

	src.priority = 1;
	obs_parse_av1_packet(&out, &src);
	assert_false(out.keyframe);
	assert_int_equal(out.priority, 1);
	assert_int_equal(out.drop_priority, 1);
	obs_encoder_packet_release(&out);

	src.priority = 0;
	src.data[2] = 0x30;
	src.keyframe = true;
	obs_parse_av1_packet(&out, &src);
	assert_true(out.keyframe);
	assert_int_equal(out.priority, 1);
	obs_encoder_packet_release(&out);
}

/* Everything from an OBU that is not valid on is dropped. */
static void test_av1_cut_packet(void **state)
{
	UNUSED_PARAMETER(state);

	static const uint8_t cut[] = {0x32, 0x05, 0x10};
	struct buffer in = {0};
	struct encoder_packet src;
	struct encoder_packet out;

	APPEND(&in, sequence);
	APPEND(&in, cut);
	APPEND(&in, sequence);
	in.size = sizeof(sequence) + sizeof(cut);
	src = video_packet(&in);
	obs_parse_av1_packet(&out, &src);
	assert_int_equal(out.size, sizeof(sequence));
	assert_memory_equal(out.data, sequence, sizeof(sequence));
	assert_false(out.keyframe);
	assert_int_equal(out.priority, 0);
	obs_encoder_packet_release(&out);

	/* the packet can be left empty, but it has data to release */
	in.size = 0;
	APPEND(&in, delimiter);
	src = video_packet(&in);
	obs_parse_av1_packet(&out, &src);
	assert_int_equal(out.size, 0);
	assert_non_null(out.data);
	obs_encoder_packet_release(&out);
}

/* The source can be the new packet. */
static void test_av1_packet_in_place(void **state)
{
	UNUSED_PARAMETER(state);

	struct buffer in = {.data = {0x12, 0x00, 0x32, 0x01, 0x10}, .size = 5};
	struct encoder_packet packet = video_packet(&in);

	obs_parse_av1_packet(&packet, &packet);
	assert_int_equal(packet.size, 3);
	assert_memory_equal(packet.data, in.data + 2, 3);
	assert_true(packet.keyframe);
	assert_int_equal(packet.priority, 3);
	obs_encoder_packet_release(&packet);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
#ifdef ENABLE_HEVC
		cmocka_unit_test(test_hevc_record),
		cmocka_unit_test(test_hevc_order),
		cmocka_unit_test(test_hevc_copy),
		cmocka_unit_test(test_hevc_short),
		cmocka_unit_test(test_hevc_missing_set),
		cmocka_unit_test(test_hevc_set_counts),
		cmocka_unit_test(test_hevc_malformed_sps),
#endif
		cmocka_unit_test(test_av1_record),
		cmocka_unit_test(test_av1_metadata),
		cmocka_unit_test(test_av1_copy),
		cmocka_unit_test(test_av1_invalid),
		cmocka_unit_test(test_av1_packet),
		cmocka_unit_test(test_av1_priority),
		cmocka_unit_test(test_av1_encoder_priority),
		cmocka_unit_test(test_av1_cut_packet),
		cmocka_unit_test(test_av1_packet_in_place),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
