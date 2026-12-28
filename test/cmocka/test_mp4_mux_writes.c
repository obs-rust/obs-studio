/* In which order the Hybrid MP4/MOV muxer writes its file, and what is left if
 * the disk fails in between (#7692).
 *
 * A crash or a full disk cuts the file off after some write. How much of it
 * players can read then depends on the order of the writes, so the order is
 * fixed here: all bytes as they are written, and the seeks between them. (Not
 * how many writes they take: the buffered file writer joins them.) Then every
 * write and seek fails once, as that writer does it: nothing works after that.
 * What was written before must be the same as in the complete recording, and
 * every packet must be let go of exactly once.
 *
 * The muxer's source is built into this file with its encoder and output
 * queries sent to the stubs below, so the test needs no obs_startup() and no
 * display. It uses only the functions of mp4-mux.h. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
/* Before cmocka.h, which otherwise typedefs a 32-bit uintptr_t with the
 * Apple SDK. */
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>
#include <time.h>

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/serializer.h>

/* The stubs pass pointers through uintptr_t (#7565). */
_Static_assert(sizeof(uintptr_t) == sizeof(void *), "uintptr_t holds a pointer");

/* ------------------------------------------------------------------------ */
/* Stub encoders                                                            */

struct stub_encoder {
	enum obs_encoder_type type;
	const char *codec;
	const uint8_t *extra;
	size_t extra_size;
};

static const uint8_t avc_header[] = {
	0, 0, 0, 1, 0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50, /* SPS */
	0, 0, 0, 1, 0x68, 0xeb, 0xe3, 0xcb,                         /* PPS */
};
static const uint8_t aac_header[] = {0x11, 0x90};

static struct stub_encoder video_encoder = {OBS_ENCODER_VIDEO, "h264", avc_header, sizeof(avc_header)};
static struct stub_encoder aac_encoder = {OBS_ENCODER_AUDIO, "aac", aac_header, sizeof(aac_header)};
static struct stub_encoder pcm_encoder = {OBS_ENCODER_AUDIO, "pcm_s16le", NULL, 0};
/* Not a track of the output */
static struct stub_encoder other_encoder = {OBS_ENCODER_AUDIO, "aac", aac_header, sizeof(aac_header)};

static struct stub_encoder *stub(const obs_encoder_t *enc)
{
	return (struct stub_encoder *)(uintptr_t)enc;
}

static obs_encoder_t *handle(struct stub_encoder *e)
{
	return (obs_encoder_t *)e;
}

static const struct video_output_info stub_video = {
	.fps_num = 60,
	.fps_den = 1,
	.colorspace = VIDEO_CS_709,
	.range = VIDEO_RANGE_PARTIAL,
};
static const struct audio_output_info stub_audio = {
	.samples_per_sec = 48000,
	.speakers = SPEAKERS_STEREO,
};

static obs_encoder_t *stub_output_video(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? handle(&video_encoder) : NULL;
}

static obs_encoder_t *stub_output_audio(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? handle(&aac_encoder) : idx == 1 ? handle(&pcm_encoder) : NULL;
}

static bool stub_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	*data = (uint8_t *)(uintptr_t)stub(enc)->extra;
	*size = stub(enc)->extra_size;
	return *size != 0;
}

const char *obs_module_text(const char *val)
{
	return val;
}

/* The muxer sees these instead of libobs, its inline header functions too. */
#define obs_output_get_name(output) "test"
#define obs_output_get_video_encoder2 stub_output_video
#define obs_output_get_audio_encoder stub_output_audio
#define obs_encoder_get_ref(enc) (enc)
#define obs_encoder_release(enc) ((void)(enc))
#define obs_encoder_get_type(enc) (stub(enc)->type)
#define obs_encoder_get_codec(enc) (stub(enc)->codec)
/* The chapter track has no encoder. */
#define obs_encoder_get_name(enc) ((enc) ? stub(enc)->codec : NULL)
#define obs_encoder_get_id(enc) (stub(enc)->codec)
#define obs_encoder_get_settings(enc) ((void)(enc), (obs_data_t *)NULL)
#define obs_encoder_get_extra_data stub_extra_data
#define obs_encoder_get_width(enc) ((void)(enc), 1920u)
#define obs_encoder_get_height(enc) ((void)(enc), 1080u)
#define obs_encoder_get_sample_rate(enc) ((void)(enc), 48000u)
#define obs_encoder_get_frame_size(enc) ((void)(enc), (size_t)1024)
#define obs_encoder_video(enc) ((void)(enc), (video_t *)NULL)
#define obs_encoder_audio(enc) ((void)(enc), (audio_t *)NULL)
#define video_output_get_info(video) ((void)(video), &stub_video)
#define audio_output_get_info(audio) ((void)(audio), &stub_audio)
#define audio_output_get_channels(audio) ((void)(audio), (size_t)2)
#define audio_output_get_sample_rate(audio) ((void)(audio), 48000u)
#define obs_get_version_string() "1.2.3"

#include "plugins/obs-outputs/build/obs-outputs-mp4-mux.pch.h"

/* The file holds the time of its creation. */
#define time(result) ((void)(result), (time_t)1700000000)

#include "plugins/obs-outputs/mp4-mux.c.h"

#undef time

/* ------------------------------------------------------------------------ */
/* A file that can fail, and a record of the calls that reached it          */

#define NEVER SIZE_MAX
#define MAX_CALLS 512

struct sink {
	uint8_t *buf;
	size_t num;
	size_t capacity;
	size_t pos;

	size_t calls;     /* writes and seeks, without those that failed */
	size_t fail_from; /* this call fails, and all after it */
	bool failed;
	size_t seeks;
	uint64_t hash;                  /* of the bytes and seeks in their order: FNV-1a, 64 bit */
	uint64_t hashes[MAX_CALLS + 1]; /* before each call, and after the last */
};

static void hash_bytes(uint64_t *hash, const void *data, size_t size)
{
	const uint8_t *bytes = data;
	for (size_t i = 0; i < size; i++)
		*hash = (*hash ^ bytes[i]) * 0x100000001b3ULL;
}

static void hash_number(uint64_t *hash, uint64_t value)
{
	uint8_t bytes[8];
	for (size_t i = 0; i < sizeof(bytes); i++)
		bytes[i] = (uint8_t)(value >> (8 * i));
	hash_bytes(hash, bytes, sizeof(bytes));
}

static void count_call(struct sink *f)
{
	assert_true(f->calls < MAX_CALLS);
	f->hashes[++f->calls] = f->hash;
}

static bool sink_fails(struct sink *f)
{
	if (f->calls == f->fail_from)
		f->failed = true;
	return f->failed;
}

static size_t sink_write(void *param, const void *data, size_t size)
{
	struct sink *f = param;
	if (sink_fails(f))
		return 0;

	size_t end = f->pos + size;
	if (end > f->capacity) {
		f->capacity = end * 2;
		f->buf = brealloc(f->buf, f->capacity);
	}
	memcpy(f->buf + f->pos, data, size);

	hash_bytes(&f->hash, data, size);
	count_call(f);

	f->pos = end;
	if (end > f->num)
		f->num = end;
	return size;
}

static int64_t sink_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	struct sink *f = param;
	if (sink_fails(f))
		return -1;

	assert_int_equal(type, SERIALIZE_SEEK_START);
	assert_true(offset >= 0 && (size_t)offset <= f->num);
	hash_number(&f->hash, (uint64_t)offset);
	f->seeks++;
	count_call(f);

	f->pos = (size_t)offset;
	return offset;
}

static int64_t sink_get_pos(void *param)
{
	const struct sink *f = param;
	return f->failed ? -1 : (int64_t)f->pos;
}

/* ------------------------------------------------------------------------ */
/* A short recording: 60 fps H.264 with B-frames and a keyframe every 12     */
/* frames, AAC and PCM                                                       */

#define FRAMES 45
#define MAX_PACKETS 256

struct recording {
	const char *name;
	int flags;
	enum mp4_flavor flavor;
	bool chapters;
	/* Recorded before the queues moved to Rust. The original C muxer goes
	 * through the same states of the file, and more only within its ftyp.
	 * #8032 writes each fragment header as a free box and patches its type to
	 * moof once it is whole, adding two seeks and a four-byte write per
	 * fragment. The finalised bytes are unchanged; only the order differs. */
	size_t seeks;
	size_t size;
	uint64_t hash;
};

static const struct recording recordings[] = {
	{"mp4", 0, FLAVOR_MP4, false, 10, 8853, 0x5a1b6ebd24dbc670ULL},
	{"mp4, negative cts, chapters", MP4_USE_NEGATIVE_CTS, FLAVOR_MP4, true, 10, 9544, 0xfe71811408002220ULL},
	{"mp4, fragmented", MP4_SKIP_FINALISATION, FLAVOR_MP4, false, 8, 6019, 0x07a28ea68e4114c4ULL},
	{"mov, chapters", 0, FLAVOR_MOV, true, 10, 9921, 0x5e2ddf47dbe13f99ULL},
};
#define RECORDINGS (sizeof(recordings) / sizeof(recordings[0]))

struct session {
	struct sink file;
	struct serializer s;
	struct mp4_mux *mux;
	/* The test's own reference to each packet it made */
	long *packets[MAX_PACKETS];
	size_t num_packets;
};

static void submit(struct session *r, struct stub_encoder *enc, const uint8_t *data, size_t size, int64_t pts,
		   int64_t dts, int32_t den, bool keyframe, bool accepted)
{
	/* refcounted packet data, as obs_encoder_packet_create_instance makes */
	long *refs = bmalloc(sizeof(long) + size);
	*refs = 2; /* the output's and the test's */
	memcpy(refs + 1, data, size);
	assert_true(r->num_packets < MAX_PACKETS);
	r->packets[r->num_packets++] = refs;

	struct encoder_packet pkt = {
		.data = (uint8_t *)(refs + 1),
		.size = size,
		.pts = pts,
		.dts = dts,
		.timebase_num = 1,
		.timebase_den = den,
		.type = enc->type,
		.keyframe = keyframe,
		.encoder = handle(enc),
	};
	pkt.dts_usec = pkt.dts * 1000000 / den;
	pkt.sys_dts_usec = pkt.dts_usec;

	assert_int_equal(mp4_mux_submit_packet(r->mux, &pkt), accepted);
	obs_encoder_packet_release(&pkt);
}

/* What mp4-output.c does with the muxer. Ends after `stop_at` packets, and
 * after the first one the file cannot take. */
static void record(struct session *r, const struct recording *kind, size_t fail_from, size_t stop_at)
{
	memset(r, 0, sizeof(*r));
	r->file.fail_from = fail_from;
	r->file.hash = r->file.hashes[0] = 0xcbf29ce484222325ULL;
	r->s = (struct serializer){
		.data = &r->file,
		.write = sink_write,
		.seek = sink_seek,
		.get_pos = sink_get_pos,
	};
	r->mux = mp4_mux_create(NULL, &r->s, (enum mp4_mux_flags)kind->flags, kind->flavor);
	assert_non_null(r->mux);

	int64_t audio = 0;
	for (int64_t frame = 0; frame < FRAMES; frame++) {
		const int64_t in_gop = frame % 12;
		const int64_t offset = in_gop == 0 || in_gop == 11 ? 1 : in_gop % 2 ? 2 : 0;
		uint8_t data[48] = {0, 0, 0, 1, in_gop ? 0x41 : 0x65};

		if (kind->chapters && frame == 20)
			assert_true(mp4_mux_add_chapter(r->mux, frame * 1000000 / 60, "Chapter"));

#define MORE (r->num_packets < stop_at && !r->file.failed)
		if (!MORE)
			return;
		memset(data + 5, 0x33, sizeof(data) - 5);
		submit(r, &video_encoder, data, 16 + (size_t)(frame % 7), frame - 1 + offset, frame - 1, 60,
		       in_gop == 0, true);

		for (; audio * 1024 * 60 <= (frame + 1) * 48000; audio++) {
			if (!MORE)
				return;
			memset(data, 0xa5, sizeof(data));
			submit(r, &aac_encoder, data, 8 + (size_t)(audio % 5), audio * 1024, audio * 1024, 48000, true,
			       true);
			if (!MORE)
				return;
			memset(data, 0x5a, sizeof(data));
			submit(r, &pcm_encoder, data, 32, audio * 1024, audio * 1024, 48000, true, true);
		}
#undef MORE
	}
}

/* Every packet has only the test's reference left. */
static void end(struct session *r)
{
	mp4_mux_destroy(r->mux);
	for (size_t i = 0; i < r->num_packets; i++) {
		assert_int_equal(*r->packets[i], 1);
		bfree(r->packets[i]);
	}
	bfree(r->file.buf);
}

/* ------------------------------------------------------------------------ */

static void the_order_is_unchanged(void **state)
{
	(void)state;
	bool same = true;

	for (size_t i = 0; i < RECORDINGS; i++) {
		const struct recording *kind = &recordings[i];
		const long allocations = bnum_allocs();
		struct session r;

		record(&r, kind, NEVER, NEVER);
		assert_true(mp4_mux_finalise(r.mux));
		print_message("%s: %zu seeks, %zu bytes, 0x%016llx, %zu calls, %zu packets\n", kind->name, r.file.seeks,
			      r.file.num, (unsigned long long)r.file.hash, r.file.calls, r.num_packets);
		same = same && r.file.seeks == kind->seeks && r.file.num == kind->size && r.file.hash == kind->hash;
		end(&r);
		assert_int_equal(bnum_allocs(), allocations);
	}
	assert_true(same);
}

/* A failure at any call leaves what the calls before it wrote, and nothing is
 * written after it. */
static void a_failed_write_leaves_the_file_before_it(void **state)
{
	(void)state;

	for (size_t i = 0; i < RECORDINGS; i++) {
		const struct recording *kind = &recordings[i];
		struct session whole;

		record(&whole, kind, NEVER, NEVER);
		assert_true(mp4_mux_finalise(whole.mux));

		for (size_t fail_from = 0; fail_from < whole.file.calls; fail_from++) {
			const long allocations = bnum_allocs();
			struct session cut;

			record(&cut, kind, fail_from, NEVER);
			/* What mp4-output.c does when the position is -1 */
			assert_true(mp4_mux_finalise(cut.mux));
			assert_true(cut.file.failed);
			assert_int_equal(cut.file.calls, fail_from);
			assert_true(cut.file.hash == whole.file.hashes[fail_from]);
			end(&cut);
			assert_int_equal(bnum_allocs(), allocations);
		}
		end(&whole);
	}
}

/* A recording can end without its final fragment, after any packet. */
static void destroying_the_muxer_lets_go_of_queued_packets(void **state)
{
	(void)state;
	struct session r;

	record(&r, &recordings[1], NEVER, NEVER);
	const size_t packets = r.num_packets;
	end(&r);

	for (size_t stop_at = 0; stop_at < packets; stop_at++) {
		const long allocations = bnum_allocs();

		record(&r, &recordings[1], NEVER, stop_at);
		assert_int_equal(r.num_packets, stop_at);
		end(&r);
		assert_int_equal(bnum_allocs(), allocations);
	}
}

/* A packet of an encoder without a track is refused, before and between the
 * others, and changes nothing. */
static void a_refused_packet_is_not_kept(void **state)
{
	(void)state;
	const uint8_t data[8] = {1, 2, 3, 4, 5, 6, 7, 8};
	const long allocations = bnum_allocs();
	struct session r;

	record(&r, &recordings[0], NEVER, 1);
	const size_t calls = r.file.calls;
	submit(&r, &other_encoder, data, sizeof(data), 0, 0, 48000, true, false);
	assert_int_equal(*r.packets[r.num_packets - 1], 1);
	assert_int_equal(r.file.calls, calls);
	end(&r);
	assert_int_equal(bnum_allocs(), allocations);
}

#ifdef ENABLE_HEVC
/* An HEVC encoder header that has a start code but no PPS: no hvcC can be
 * built from it (#7862). */
static const uint8_t hevc_no_pps[] = {
	0,    0,    0,    1,    0x40, 0x01, 0x0c, 0x01, 0xff, 0xff, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00,
	0x90, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0x95, 0x90, 0x09, /* VPS */
	0,    0,    0,    1,    0x42, 0x01, 0x01, 0x01, 0x60, 0x00, 0x00, 0x03, 0x00, 0x90, 0x00, 0x00,
	0x03, 0x00, 0x00, 0x03, 0x00, 0x1e, 0xa0, 0x10, 0x20, 0x20, 0x59, 0x65, 0x64, 0x92, 0x4c, 0xaf,
	0x01, 0x68, 0x08, 0x00, 0x00, 0x03, 0x00, 0x08, 0x00, 0x00, 0x03, 0x00, 0xf0, 0x40, /* SPS */
};

/* Boxes whose content is more boxes, and how many bytes come before them. */
static bool box_children(const uint8_t type[4], size_t *skip)
{
	static const struct {
		char type[5];
		size_t skip;
	} containers[] = {
		{"moov", 0}, {"trak", 0}, {"mdia", 0}, {"minf", 0}, {"stbl", 0},  {"dinf", 0},  {"edts", 0},
		{"mvex", 0}, {"moof", 0}, {"traf", 0}, {"stsd", 8}, {"hvc1", 78}, {"avc1", 78},
	};
	for (size_t i = 0; i < sizeof(containers) / sizeof(containers[0]); i++) {
		if (memcmp(type, containers[i].type, 4) == 0) {
			*skip = containers[i].skip;
			return true;
		}
	}
	return false;
}

/* Every box from `pos` to `end` fits exactly: no box claims bytes past its
 * parent, and the children of a container add up to it. Counts the boxes of
 * `type`. */
static void check_boxes(const uint8_t *buf, size_t pos, size_t end, const char *type, size_t *found)
{
	while (pos < end) {
		assert_true(end - pos >= 8);
		const uint8_t *b = buf + pos;
		uint64_t size = ((uint64_t)b[0] << 24) | ((uint64_t)b[1] << 16) | ((uint64_t)b[2] << 8) | b[3];
		size_t header = 8;
		if (size == 1) {
			assert_true(end - pos >= 16);
			size = 0;
			for (size_t i = 8; i < 16; i++)
				size = (size << 8) | b[i];
			header = 16;
		}
		if (size < header || size > end - pos) {
			fprintf(stderr, "box %.4s at %zu has size %llu, %zu bytes are left\n", (const char *)b + 4, pos,
				(unsigned long long)size, end - pos);
			fail();
		}
		if (memcmp(b + 4, type, 4) == 0)
			(*found)++;
		size_t skip;
		if (box_children(b + 4, &skip)) {
			assert_true(header + skip <= size);
			check_boxes(buf, pos + header + skip, pos + (size_t)size, type, found);
		}
		pos += (size_t)size;
	}
}

/* An HEVC track whose encoder header cannot be turned into an hvcC gets no
 * hvcC box. Before, it got a box that announced the size of the parameter
 * sets but held none of them, so the boxes after it were read as its content
 * and the moov came out wrong (#7862). */
static void an_unusable_hevc_header_writes_no_box(void **state)
{
	(void)state;
	const struct stub_encoder h264 = video_encoder;
	video_encoder = (struct stub_encoder){OBS_ENCODER_VIDEO, "hevc", hevc_no_pps, sizeof(hevc_no_pps)};

	for (size_t i = 0; i < RECORDINGS; i++) {
		const long allocations = bnum_allocs();
		struct session r;
		size_t hvcc = 0;

		record(&r, &recordings[i], NEVER, NEVER);
		assert_true(mp4_mux_finalise(r.mux));
		check_boxes(r.file.buf, 0, r.file.num, "hvcC", &hvcc);
		assert_int_equal(hvcc, 0);
		end(&r);
		assert_int_equal(bnum_allocs(), allocations);
	}
	video_encoder = h264;
}
#endif

static void quiet(int level, const char *format, va_list args, void *param)
{
	(void)level;
	(void)format;
	(void)args;
	(void)param;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(the_order_is_unchanged),
		cmocka_unit_test(a_failed_write_leaves_the_file_before_it),
		cmocka_unit_test(destroying_the_muxer_lets_go_of_queued_packets),
		cmocka_unit_test(a_refused_packet_is_not_kept),
#ifdef ENABLE_HEVC
		cmocka_unit_test(an_unusable_hevc_header_writes_no_box),
#endif
	};
	base_set_log_handler(quiet, NULL);
	return cmocka_run_group_tests(tests, NULL, NULL);
}
