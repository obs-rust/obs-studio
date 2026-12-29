/* How the Hybrid MP4/MOV muxer builds its moof and moov boxes in memory
 * (#7454): one moof pass per fragment into a buffer it keeps, and one
 * reservation for the final moov, with the same bytes in the file as before.
 * Also the frame times in the fragments (#7473).
 *
 * The muxer's source is built into this file with its encoder and output
 * queries sent to the stubs below, so the test needs no obs_startup() and no
 * display. Its array serializers are the real ones behind a write function
 * that counts. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
/* Before cmocka.h, which otherwise typedefs a 32-bit uintptr_t with the
 * Apple SDK. */
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/array-serializer.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/platform.h>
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

/* ------------------------------------------------------------------------ */
/* Counting array serializer                                                */

static size_t (*array_write)(void *, const void *, size_t);

static struct {
	size_t writes; /* calls of the write function */
	size_t grows;  /* changes of a buffer's capacity */
	size_t moofs;  /* moof boxes started */
	size_t peak;   /* largest capacity */
	struct {
		const void *data;
		size_t capacity;
	} seen[8];
} counts;

static size_t *seen_capacity(const void *data)
{
	for (size_t i = 0; i < 8; i++) {
		if (!counts.seen[i].data)
			counts.seen[i].data = data;
		if (counts.seen[i].data == data)
			return &counts.seen[i].capacity;
	}
	fprintf(stderr, "more than 8 array serializers\n");
	fail();
	return NULL;
}

static size_t counting_write(void *param, const void *data, size_t size)
{
	struct array_output_data *out = param;
	size_t *seen = seen_capacity(param);
	size_t ret = array_write(param, data, size);

	counts.writes++;
	if (size == 4 && memcmp(data, "moof", 4) == 0)
		counts.moofs++;
	if (out->bytes.capacity != *seen) {
		counts.grows++;
		*seen = out->bytes.capacity;
	}
	if (out->bytes.capacity > counts.peak)
		counts.peak = out->bytes.capacity;
	return ret;
}

static void counting_init(struct serializer *s, struct array_output_data *data)
{
	array_output_serializer_init(s, data);
	array_write = s->write;
	s->write = counting_write;
	*seen_capacity(data) = 0;
}

static void reset_counts(void)
{
	counts.writes = counts.grows = counts.moofs = counts.peak = 0;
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
#define array_output_serializer_init counting_init

#include "plugins/obs-outputs/build/obs-outputs-mp4-mux.pch.h"

#include "plugins/obs-outputs/mp4-mux.c.h"

/* ------------------------------------------------------------------------ */
/* The file: memory, with an optional hole that moves what follows it       */

struct sink {
	uint8_t *buf;
	size_t num;
	size_t capacity;
	size_t pos;
	/* offsets at or above hole_at are reported hole_size higher */
	size_t hole_at;
	int64_t hole_size;
};

static size_t sink_write(void *param, const void *data, size_t size)
{
	struct sink *f = param;
	size_t end = f->pos + size;
	if (end > f->capacity) {
		f->capacity = end * 2;
		f->buf = brealloc(f->buf, f->capacity);
	}
	memcpy(f->buf + f->pos, data, size);
	f->pos = end;
	if (end > f->num)
		f->num = end;
	return size;
}

static int64_t sink_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	struct sink *f = param;
	/* The muxer seeks only to its header, which is before any hole. */
	assert_int_equal(type, SERIALIZE_SEEK_START);
	assert_true(offset >= 0 && (size_t)offset <= f->num);
	f->pos = (size_t)offset;
	return offset;
}

static int64_t sink_get_pos(void *param)
{
	struct sink *f = param;
	return (int64_t)f->pos + (f->hole_size && f->pos >= f->hole_at ? f->hole_size : 0);
}

/* FNV-1a, 64 bit */
static uint64_t sink_hash(const struct sink *f)
{
	uint64_t hash = 0xcbf29ce484222325ULL;
	for (size_t i = 0; i < f->num; i++)
		hash = (hash ^ f->buf[i]) * 0x100000001b3ULL;
	return hash;
}

/* ------------------------------------------------------------------------ */
/* Workload: 60 fps H.264 with a keyframe every `gop` frames, AAC and PCM   */

#define AAC_BYTE 0xa5
#define PCM_BYTE 0x5a

struct workload {
	struct sink file;
	struct serializer s;
	struct mp4_mux *mux;
	int64_t frame;
	int64_t audio;
	int64_t gop;
	int64_t skipped; /* a frame the encoder leaves out, or 0 */
};

static void submit(struct mp4_mux *mux, struct stub_encoder *enc, const uint8_t *data, size_t size, int64_t pts,
		   int64_t dts, int32_t den, bool keyframe)
{
	/* refcounted packet data, as obs_encoder_packet_create_instance makes */
	long *refs = bmalloc(sizeof(long) + size);
	*refs = 1;
	memcpy(refs + 1, data, size);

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

	assert_true(mp4_mux_submit_packet(mux, &pkt));
	obs_encoder_packet_release(&pkt);
}

static void submit_frame(struct workload *w)
{
	/* Composition offsets 1, 2, 0, 2, 0 ..., with dts one frame early as
	 * encoders with B-frames write it. All frames of a GOP are shown before the next keyframe. */
	const int64_t in_gop = w->frame % w->gop;
	const int64_t offset = in_gop == 0 || in_gop == w->gop - 1 ? 1 : in_gop % 2 ? 2 : 0;
	const bool key = in_gop == 0;
	uint8_t data[48] = {0, 0, 0, 1, key ? 0x65 : 0x41};

	memset(data + 5, 0x33, sizeof(data) - 5);
	submit(w->mux, &video_encoder, data, 16 + (size_t)(w->frame % 7), w->frame - 1 + offset, w->frame - 1, 60, key);
	w->frame++;
	if (w->skipped && w->frame == w->skipped)
		w->frame++;

	/* 1024-sample AAC frames and the PCM of the same time */
	for (; w->audio * 1024 * 60 <= w->frame * 48000; w->audio++) {
		memset(data, AAC_BYTE, sizeof(data));
		submit(w->mux, &aac_encoder, data, 8 + (size_t)(w->audio % 5), w->audio * 1024, w->audio * 1024, 48000,
		       true);
		memset(data, PCM_BYTE, sizeof(data));
		submit(w->mux, &pcm_encoder, data, 32, w->audio * 1024, w->audio * 1024, 48000, true);
	}
}

static void workload_start(struct workload *w, int flags, enum mp4_flavor flavor, int64_t gop)
{
	memset(w, 0, sizeof(*w));
	memset(&counts, 0, sizeof(counts));
	w->gop = gop;
	w->s = (struct serializer){
		.data = &w->file,
		.write = sink_write,
		.seek = sink_seek,
		.get_pos = sink_get_pos,
	};
	w->mux = mp4_mux_create(NULL, &w->s, (enum mp4_mux_flags)flags, flavor);
	assert_non_null(w->mux);
	w->mux->creation_time = 0xe0000000;
}

static void workload_end(struct workload *w)
{
	mp4_mux_destroy(w->mux);
	bfree(w->file.buf);
}

/* ------------------------------------------------------------------------ */
/* Same file as before                                                      */

struct expected_file {
	const char *name;
	int flags;
	enum mp4_flavor flavor;
	bool chapters;
	bool above_4gib;
	/* recorded from the muxer that wrote every moof twice */
	size_t size;
	uint64_t hash;
};

static const struct expected_file expected_files[] = {
	{"mp4", 0, FLAVOR_MP4, false, false, 287614, 0xbfe0f2e6ac562d65ULL},
	{"mp4, negative cts", MP4_USE_NEGATIVE_CTS, FLAVOR_MP4, false, false, 287618, 0x9ed3138222637e67ULL},
	{"mp4, chapters", 0, FLAVOR_MP4, true, false, 288391, 0xe4fc94c159d6dc51ULL},
	{"mp4, co64", 0, FLAVOR_MP4, false, true, 288814, 0xa1263b28baf3d7a7ULL},
	{"mp4, fragmented", MP4_SKIP_FINALISATION, FLAVOR_MP4, false, false, 228084, 0x30c76ff3a1f6df93ULL},
	{"mov, chapters", 0, FLAVOR_MOV, true, false, 288772, 0xd385c9bbe88d6e4bULL},
};

static void the_file_is_unchanged(void **state)
{
	(void)state;
	bool same = true;

	for (size_t i = 0; i < sizeof(expected_files) / sizeof(expected_files[0]); i++) {
		const struct expected_file *e = &expected_files[i];
		struct workload w;

		workload_start(&w, e->flags, e->flavor, 30);
		if (e->above_4gib) {
			w.file.hole_at = 20000;
			w.file.hole_size = 5LL << 30;
		}
		if (e->chapters) {
			mp4_mux_add_chapter(w.mux, 2000000, "Second");
			mp4_mux_add_chapter(w.mux, 5000000, "Third");
		}
		/* More table entries than one block of the writers holds. */
		for (size_t frame = 0; frame < 3000; frame++)
			submit_frame(&w);
		assert_true(mp4_mux_finalise(w.mux));

		uint64_t hash = sink_hash(&w.file);
		if (w.file.num != e->size || hash != e->hash) {
			print_error("%s: %zu bytes, hash 0x%016llx; expected %zu, 0x%016llx\n", e->name, w.file.num,
				    (unsigned long long)hash, e->size, (unsigned long long)e->hash);
			same = false;
		}
		workload_end(&w);
	}
	assert_true(same);
}

static uint32_t rb32(const uint8_t *p)
{
	return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}

/* Every trun's data_offset leads from its moof to the track's own samples. */
static void data_offsets_reach_the_samples(void **state)
{
	(void)state;
	struct workload w;
	size_t moofs = 0, truns = 0;

	workload_start(&w, MP4_SKIP_FINALISATION, FLAVOR_MP4, 30);
	for (size_t i = 0; i < 300; i++)
		submit_frame(&w);
	assert_true(mp4_mux_finalise(w.mux));

	const uint8_t *buf = w.file.buf;
	for (size_t box = 0; box + 8 <= w.file.num; box += rb32(buf + box)) {
		assert_true(rb32(buf + box) >= 8);
		if (memcmp(buf + box + 4, "moof", 4) != 0)
			continue;
		moofs++;
		const size_t box_end = box + rb32(buf + box);
		/* traf boxes follow the 8-byte header and the mfhd */
		for (size_t traf = box + 8 + 16; traf < box_end; traf += rb32(buf + traf)) {
			assert_memory_equal(buf + traf + 4, "traf", 4);
			const size_t tfhd = traf + 8;
			const size_t trun = tfhd + rb32(buf + tfhd) + 20;
			assert_memory_equal(buf + tfhd + 4, "tfhd", 4);
			assert_memory_equal(buf + trun + 4, "trun", 4);
			truns++;

			const uint32_t track = rb32(buf + tfhd + 12);
			const size_t base = rb32(buf + tfhd + 20);
			assert_int_equal(base, box);
			const uint8_t *sample = buf + base + rb32(buf + trun + 16);
			assert_true(sample > buf + box_end && sample + 5 < buf + w.file.num);
			if (track == 1)
				assert_int_equal(sample[4], 0x65); /* the keyframe, after its length */
			else
				assert_int_equal(sample[0], track == 2 ? AAC_BYTE : PCM_BYTE);
		}
	}
	assert_int_equal(moofs, 10);
	assert_int_equal(truns, 30);
	workload_end(&w);
}

/* The decode times of the video samples as a reader of the fragments gets them:
 * each tfdt, then the durations in trun or else the default in tfhd (the trex
 * default is 0). */
static size_t read_video_times(const struct sink *f, int64_t *times, size_t max)
{
	const uint8_t *buf = f->buf;
	size_t num = 0;

	for (size_t box = 0; box + 8 <= f->num; box += rb32(buf + box)) {
		assert_true(rb32(buf + box) >= 8);
		if (memcmp(buf + box + 4, "moof", 4) != 0)
			continue;

		/* The video is track 1, the first traf after the mfhd. */
		const uint8_t *tfhd = buf + box + 8 + 16 + 8;
		assert_memory_equal(tfhd + 4, "tfhd", 4);
		assert_int_equal(rb32(tfhd + 12), 1);
		const uint8_t *tfdt = tfhd + rb32(tfhd);
		assert_memory_equal(tfdt + 4, "tfdt", 4);
		const uint8_t *trun = tfdt + rb32(tfdt);
		assert_memory_equal(trun + 4, "trun", 4);

		const uint32_t default_duration = rb32(tfhd + 8) & DEFAULT_SAMPLE_DURATION_PRESENT ? rb32(tfhd + 24)
												   : 0;
		const uint32_t flags = rb32(trun + 8) & 0xffffff;
		const uint32_t count = rb32(trun + 12);
		int64_t time = (int64_t)rb32(tfdt + 16);

		/* after the data_offset and the first_sample_flags */
		const uint8_t *sample = trun + 24;
		for (uint32_t i = 0; i < count; i++) {
			uint32_t duration = default_duration;
			if (flags & SAMPLE_DURATION_PRESENT) {
				duration = rb32(sample);
				sample += 4;
			}
			sample += 8; /* size and composition offset */

			assert_true(num < max);
			times[num++] = time;
			time += duration;
		}
		assert_ptr_equal(sample, trun + rb32(trun));
	}
	return num;
}

static void fragments_keep_the_time_of_every_frame(void **state)
{
	(void)state;
	/* no frame left out, one within a fragment, and the last of a fragment */
	const int64_t skipped[] = {0, 45, 89};
	bool same = true;

	for (size_t i = 0; i < sizeof(skipped) / sizeof(skipped[0]); i++) {
		struct workload w;
		int64_t submitted[150], read[150];
		size_t wrong = 0;

		workload_start(&w, MP4_SKIP_FINALISATION, FLAVOR_MP4, 30);
		w.skipped = skipped[i];
		for (size_t frame = 0; frame < 150; frame++) {
			submitted[frame] = w.frame;
			submit_frame(&w);
		}
		assert_true(mp4_mux_finalise(w.mux));

		assert_int_equal(read_video_times(&w.file, read, 150), 150);
		for (size_t frame = 0; frame < 150; frame++)
			wrong += read[frame] != submitted[frame];
		if (wrong) {
			fprintf(stderr, "frame %d left out: %zu frames have a wrong time\n", (int)skipped[i], wrong);
			same = false;
		}
		workload_end(&w);
	}
	assert_true(same);
}

/* ------------------------------------------------------------------------ */
/* What building the boxes costs                                            */

static void a_fragment_writes_its_moof_once_without_allocating(void **state)
{
	(void)state;
	struct workload w;

	workload_start(&w, 0, FLAVOR_MP4, 30);
	/* Warm up: the buffer may grow to the size of a fragment's moof. */
	while (w.mux->fragments_written < 8)
		submit_frame(&w);
	reset_counts();

	while (w.mux->fragments_written < 58)
		submit_frame(&w);
	print_message("50 fragments: %zu moof passes, %zu buffer allocations, %zu writes\n", counts.moofs, counts.grows,
		      counts.writes);
	assert_int_equal(counts.moofs, 50);
	assert_int_equal(counts.grows, 0);
	workload_end(&w);
}

/* ------------------------------------------------------------------------ */
/* #8032: a fragment header is a free box until it is complete              */

/* A recording that ends inside a fragment header must leave a box players skip,
 * not one they refuse. The header therefore reaches the file as a free box and
 * only becomes a moof once the whole header is on disk. This records what the
 * muxer writes to the file to see that order; the file is the same memory sink. */
struct box_log {
	struct sink file;
	struct serializer s;
	struct {
		uint8_t head[8]; /* the first eight bytes: a box's size, then its type */
		size_t offset;
		size_t size;   /* bytes written to the file */
		size_t wanted; /* bytes requested, before any truncation */
	} wrote[512];
	size_t num;
};

static size_t box_log_write(void *param, const void *data, size_t size)
{
	struct box_log *r = param;
	if (r->num < 512) {
		const size_t head = size < 8 ? size : 8;
		memcpy(r->wrote[r->num].head, data, head);
		memset(r->wrote[r->num].head + head, 0, 8 - head);
		r->wrote[r->num].offset = r->file.pos;
		r->wrote[r->num].size = size;
		r->wrote[r->num].wanted = size;
		r->num++;
	}
	return sink_write(&r->file, data, size);
}

static int64_t box_log_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	return sink_seek(&((struct box_log *)param)->file, offset, type);
}

static int64_t box_log_get_pos(void *param)
{
	return sink_get_pos(&((struct box_log *)param)->file);
}

static void a_fragment_header_is_a_free_box_until_it_is_complete(void **state)
{
	(void)state;
	struct box_log log;
	memset(&log, 0, sizeof(log));
	log.s = (struct serializer){
		.data = &log,
		.write = box_log_write,
		.seek = box_log_seek,
		.get_pos = box_log_get_pos,
	};

	struct mp4_mux *mux = mp4_mux_create(NULL, &log.s, MP4_SKIP_FINALISATION, FLAVOR_MP4);
	assert_non_null(mux);
	mux->creation_time = 0xe0000000;

	/* Drive frames until the first fragment header is on disk. */
	int64_t frame = 0, audio = 0;
	while (mux->fragments_written < 1) {
		assert_true(frame < 10000); /* the fragment must flush */
		const int64_t in_gop = frame % 30;
		const int64_t offset = in_gop == 0 || in_gop == 29 ? 1 : in_gop % 2 ? 2 : 0;
		const bool key = in_gop == 0;
		uint8_t data[48] = {0, 0, 0, 1, key ? 0x65 : 0x41};
		memset(data + 5, 0x33, sizeof(data) - 5);
		submit(mux, &video_encoder, data, 16 + (size_t)(frame % 7), frame - 1 + offset, frame - 1, 60, key);
		frame++;
		for (; audio * 1024 * 60 <= frame * 48000; audio++) {
			memset(data, AAC_BYTE, sizeof(data));
			submit(mux, &aac_encoder, data, 8 + (size_t)(audio % 5), audio * 1024, audio * 1024, 48000,
			       true);
			memset(data, PCM_BYTE, sizeof(data));
			submit(mux, &pcm_encoder, data, 32, audio * 1024, audio * 1024, 48000, true);
		}
	}

	/* The header reached the file as a free box (bigger than the 16-byte
	 * placeholder) and was patched to a moof by a four-byte write. A box's type
	 * is the four bytes after its size; the patch is a bare four-byte write. */
	bool free_header = false, moof_patch = false;
	for (size_t i = 0; i < log.num; i++) {
		if (log.wrote[i].size > 16 && memcmp(log.wrote[i].head + 4, "free", 4) == 0)
			free_header = true;
		if (log.wrote[i].size == 4 && memcmp(log.wrote[i].head, "moof", 4) == 0)
			moof_patch = true;
	}
	print_message("%zu file writes; free fragment header: %s, moof patch: %s\n", log.num,
		      free_header ? "yes" : "no", moof_patch ? "yes" : "no");
	assert_true(free_header);
	assert_true(moof_patch);

	mp4_mux_destroy(mux);
	bfree(log.file.buf);
}

/* A short write (e.g., disk full) must not corrupt the header: the type stays
 * "free" and no "moof" patch is written. This serializer truncates only the
 * "free" fragment-header write to simulate a short write; every other write
 * passes through, so the log records the real file order. */
struct short_write_log {
	struct box_log inner;
	size_t max_write; /* truncate the fragment header write to this */
};

static size_t short_write_log_write(void *param, const void *data, size_t size)
{
	struct short_write_log *r = param;
	const uint8_t *bytes = data;
	/* The fragment header is the "free" write larger than the 16-byte
	 * placeholder, so only it is truncated. Record the requested size so the
	 * test can prove the write was short. */
	if (size > 16 && memcmp(bytes + 4, "free", 4) == 0 && size > r->max_write) {
		const size_t written = box_log_write(&r->inner, data, r->max_write);
		if (r->inner.num > 0)
			r->inner.wrote[r->inner.num - 1].wanted = size;
		return written;
	}
	return box_log_write(&r->inner, data, size);
}

static void a_short_fragment_header_write_stays_free(void **state)
{
	(void)state;
	struct short_write_log log;
	memset(&log, 0, sizeof(log));
	log.max_write = 10; /* truncate the fragment header (which is > 16 bytes) */
	log.inner.s = (struct serializer){
		.data = &log,
		.write = short_write_log_write,
		.seek = box_log_seek,
		.get_pos = box_log_get_pos,
	};

	struct mp4_mux *mux = mp4_mux_create(NULL, &log.inner.s, MP4_SKIP_FINALISATION, FLAVOR_MP4);
	assert_non_null(mux);
	mux->creation_time = 0xe0000000;

	/* Drive frames until the first fragment header is on disk. */
	int64_t frame = 0, audio = 0;
	while (mux->fragments_written < 1) {
		assert_true(frame < 10000);
		const int64_t in_gop = frame % 30;
		const int64_t offset = in_gop == 0 || in_gop == 29 ? 1 : in_gop % 2 ? 2 : 0;
		const bool key = in_gop == 0;
		uint8_t data[48] = {0, 0, 0, 1, key ? 0x65 : 0x41};
		memset(data + 5, 0x33, sizeof(data) - 5);
		submit(mux, &video_encoder, data, 16 + (size_t)(frame % 7), frame - 1 + offset, frame - 1, 60, key);
		frame++;
		for (; audio * 1024 * 60 <= frame * 48000; audio++) {
			memset(data, AAC_BYTE, sizeof(data));
			submit(mux, &aac_encoder, data, 8 + (size_t)(audio % 5), audio * 1024, audio * 1024, 48000,
			       true);
			memset(data, PCM_BYTE, sizeof(data));
			submit(mux, &pcm_encoder, data, 32, audio * 1024, audio * 1024, 48000, true);
		}
	}

	/* The header reached the file as a free box, but no "moof" patch was
	 * written because the header write was short. */
	bool free_header = false, moof_patch = false, header_short = false;
	for (size_t i = 0; i < log.inner.num; i++) {
		if (log.inner.wrote[i].wanted > 16 && memcmp(log.inner.wrote[i].head + 4, "free", 4) == 0) {
			free_header = true;
			if (log.inner.wrote[i].size < log.inner.wrote[i].wanted)
				header_short = true;
		}
		if (log.inner.wrote[i].size == 4 && memcmp(log.inner.wrote[i].head, "moof", 4) == 0)
			moof_patch = true;
	}
	print_message("short write: free fragment header: %s, moof patch: %s, header truncated: %s\n",
		      free_header ? "yes" : "no", moof_patch ? "yes" : "no", header_short ? "yes" : "no");
	assert_true(free_header);
	assert_false(moof_patch);  /* no patch on a short write */
	assert_true(header_short); /* the guard fired: the header write was truncated */

	mp4_mux_destroy(mux);
	bfree(log.inner.file.buf);
}

static void the_final_moov_is_reserved_once(void **state)
{
	(void)state;
	struct workload w;

	/* 1,000 fragments with 100,000 video frames and 2 x 78,000 audio packets */
	workload_start(&w, 0, FLAVOR_MP4, 100);
	for (size_t i = 0; i < 100000; i++)
		submit_frame(&w);

	/* Flush first, so that only the moov is counted below. */
	w.mux->next_frag_pts = 0;
	mp4_flush_fragment(w.mux);
	assert_int_equal(w.mux->fragments_written, 1000);
	const size_t before = w.file.num;
	reset_counts();

	const uint64_t start = os_gettime_ns();
	assert_true(mp4_mux_finalise(w.mux));
	const uint64_t end = os_gettime_ns();

	/* The final flush has no packets left: an empty moof (24 bytes) and mdat. */
	const uint8_t *box = w.file.buf + before + 24 + 8;
	const size_t moov = rb32(box);
	assert_memory_equal(box + 4, "moov", 4);
	assert_int_equal(before + 24 + 8 + moov, w.file.num);
	print_message("moov of %zu bytes: %zu buffer allocations, %zu bytes at most, %zu writes, %.2f ms\n", moov,
		      counts.grows, counts.peak, counts.writes, (double)(end - start) / 1e6);
	assert_true(moov > 500000);
	assert_true(counts.grows <= 1);
	/* No more than the moov and a margin for its fixed boxes. */
	assert_true(counts.peak >= moov);
	assert_true(counts.peak < moov + moov / 4);
	/* The tables have over 300,000 entries of 4 bytes. */
	assert_true(counts.writes < 10000);
	workload_end(&w);
}

static void quiet_log(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl <= LOG_WARNING) {
		vfprintf(stderr, msg, args);
		fputc('\n', stderr);
	}
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(the_file_is_unchanged),
		cmocka_unit_test(data_offsets_reach_the_samples),
		cmocka_unit_test(fragments_keep_the_time_of_every_frame),
		cmocka_unit_test(a_fragment_writes_its_moof_once_without_allocating),
		cmocka_unit_test(a_fragment_header_is_a_free_box_until_it_is_complete),
		cmocka_unit_test(a_short_fragment_header_write_stays_free),
		cmocka_unit_test(the_final_moov_is_reserved_once),
	};
	return cmocka_run_group_tests(tests, setup, NULL);
}
