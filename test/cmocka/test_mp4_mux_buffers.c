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
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/array-serializer.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/buffered-file-serializer.h>
#include <util/file-serializer.h>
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

/* ------------------------------------------------------------------------ */
/* The finalised file is the same as if the header were written as "moof"  */

/* A file serializer that writes each fragment header as "moof" straight away,
 * the way the muxer did before #8032. The muxer's four-byte patch then writes
 * "moof" over the same bytes, so the buffer is the direct-"moof" baseline. */
struct direct_moof_sink {
	struct sink file;
	struct serializer s;
};

static size_t direct_moof_write(void *param, const void *data, size_t size)
{
	struct direct_moof_sink *r = param;
	const uint8_t *bytes = data;
	if (size > 16 && memcmp(bytes + 4, "free", 4) == 0) {
		uint8_t *copy = bmalloc(size);
		memcpy(copy, data, size);
		memcpy(copy + 4, "moof", 4);
		const size_t n = sink_write(&r->file, copy, size);
		bfree(copy);
		return n;
	}
	return sink_write(&r->file, data, size);
}

static int64_t direct_moof_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	return sink_seek(&((struct direct_moof_sink *)param)->file, offset, type);
}

static int64_t direct_moof_get_pos(void *param)
{
	return sink_get_pos(&((struct direct_moof_sink *)param)->file);
}

/* Records `frames` frames into a muxer using serializer `s` and returns the
 * number of fragments written. */
static unsigned record_with(struct serializer *s, int flags, enum mp4_flavor flavor, size_t frames)
{
	struct workload w;
	memset(&w, 0, sizeof(w));
	memset(&counts, 0, sizeof(counts));
	w.gop = 30;
	w.mux = mp4_mux_create(NULL, s, (enum mp4_mux_flags)flags, flavor);
	assert_non_null(w.mux);
	w.mux->creation_time = 0xe0000000;
	for (size_t frame = 0; frame < frames; frame++)
		submit_frame(&w);
	assert_true(mp4_mux_finalise(w.mux));
	const unsigned fragments = w.mux->fragments_written;
	mp4_mux_destroy(w.mux);
	return fragments;
}

static void the_finalised_file_is_identical_to_a_direct_moof_write(void **state)
{
	(void)state;
	const int flags[] = {0, MP4_SKIP_FINALISATION};
	bool same = true;

	for (size_t i = 0; i < sizeof(flags) / sizeof(flags[0]); i++) {
		struct sink file = {0};
		struct serializer file_s = {
			.data = &file,
			.write = sink_write,
			.seek = sink_seek,
			.get_pos = sink_get_pos,
		};
		record_with(&file_s, flags[i], FLAVOR_MP4, 300);

		struct direct_moof_sink baseline = {0};
		baseline.s = (struct serializer){
			.data = &baseline,
			.write = direct_moof_write,
			.seek = direct_moof_seek,
			.get_pos = direct_moof_get_pos,
		};
		record_with(&baseline.s, flags[i], FLAVOR_MP4, 300);

		print_message("%s: %zu bytes, direct-moof baseline %zu bytes\n", flags[i] ? "fragmented" : "finalised",
			      file.num, baseline.file.num);
		if (file.num != baseline.file.num || memcmp(file.buf, baseline.file.buf, file.num) != 0)
			same = false;
		bfree(file.buf);
		bfree(baseline.file.buf);
	}
	assert_true(same);
}

/* ------------------------------------------------------------------------ */
/* #8032: a file cut inside a fragment header reads as the fragments before */

#define SCRATCH_DIR "test_mp4_mux_buffers.tmp"
#define FRAGMENTED_FILE SCRATCH_DIR "/fragmented.mp4"
#define REFERENCE_FILE SCRATCH_DIR "/before-header.mp4"
#define CUT_FILE SCRATCH_DIR "/cut.mp4"
#define PROBE_OUT SCRATCH_DIR "/ffprobe.out"
#define PROBE_ERR SCRATCH_DIR "/ffprobe.err"
#define FFMPEG_OUT SCRATCH_DIR "/ffmpeg.out"
#define FFMPEG_ERR SCRATCH_DIR "/ffmpeg.err"
#define BUFFERED_FILE SCRATCH_DIR "/buffered.mp4"

static const char *const scratch_files[] = {
	FRAGMENTED_FILE, REFERENCE_FILE, CUT_FILE, PROBE_OUT, PROBE_ERR, FFMPEG_OUT, FFMPEG_ERR, BUFFERED_FILE,
};

static uint8_t *read_file_bytes(const char *path, size_t *size)
{
	FILE *f = os_fopen(path, "rb");
	assert_non_null(f);
	assert_int_equal(os_fseeki64(f, 0, SEEK_END), 0);
	const int64_t length = os_ftelli64(f);
	assert_true(length >= 0);
	assert_int_equal(os_fseeki64(f, 0, SEEK_SET), 0);
	uint8_t *buf = bmalloc((size_t)length + 1);
	assert_int_equal(fread(buf, 1, (size_t)length, f), (size_t)length);
	buf[length] = 0;
	fclose(f);
	*size = (size_t)length;
	return buf;
}

static bool write_file_prefix(const char *path, const uint8_t *data, size_t size)
{
	FILE *f = os_fopen(path, "wb");
	if (!f)
		return false;
	bool ok = fwrite(data, 1, size, f) == size;
	if (fclose(f) != 0)
		ok = false;
	return ok;
}

struct top_box {
	size_t offset;
	size_t size;
	char type[5];
};

static size_t find_top_boxes(const uint8_t *file, size_t size, struct top_box *boxes, size_t max)
{
	size_t pos = 0, n = 0;
	while (pos + 8 <= size && n < max) {
		const uint32_t box_size = rb32(file + pos);
		if (box_size < 8 || (size_t)box_size > size - pos)
			break;
		boxes[n].offset = pos;
		boxes[n].size = box_size;
		memcpy(boxes[n].type, file + pos + 4, 4);
		boxes[n].type[4] = '\0';
		n++;
		pos += box_size;
	}
	return n;
}

/* Runs a shell command with stdout and stderr captured to files. Returns false
 * on a non-zero exit status; `*output` still gets whatever was printed. */
static bool run_captured(const char *command, char **output, const char *out_path, const char *err_path)
{
	char full[4096];
	snprintf(full, sizeof(full), "%s > \"%s\" 2> \"%s\"", command, out_path, err_path);
	const int rc = system(full);
	size_t out_size = 0, err_size = 0;
	uint8_t *out = read_file_bytes(out_path, &out_size);
	uint8_t *err = read_file_bytes(err_path, &err_size);
	if (rc != 0) {
		fprintf(stderr, "command failed (%d): %s\n%s", rc, command, (const char *)err);
		if (out_size && out[out_size - 1] != '\n')
			fputc('\n', stderr);
		fputs((const char *)out, stderr);
	}
	bfree(err);
	if (output)
		*output = (char *)out;
	else
		bfree(out);
	return rc == 0;
}

static bool have_ffmpeg_tools(void)
{
	char *out = NULL;
	const bool probe = run_captured("ffprobe -version", &out, PROBE_OUT, PROBE_ERR);
	bfree(out);
	out = NULL;
	const bool ffmpeg = run_captured("ffmpeg -version", &out, PROBE_OUT, PROBE_ERR);
	bfree(out);
	return probe && ffmpeg;
}

static bool probe_packets(const char *path, char **output)
{
	char command[2048];
	snprintf(command, sizeof(command),
		 "ffprobe -v error -show_entries packet=stream_index,pts,dts,duration,size,flags -of csv=p=0 \"%s\"",
		 path);
	return run_captured(command, output, PROBE_OUT, PROBE_ERR);
}

static bool demux_packets(const char *path, char **output)
{
	char command[2048];
	snprintf(command, sizeof(command),
		 "ffmpeg -v error -xerror -nostdin -i \"%s\" -map 0 -c copy -f streamhash -hash md5 -", path);
	return run_captured(command, output, FFMPEG_OUT, FFMPEG_ERR);
}

/* A file serializer that ends the recording at a chosen point inside a
 * fragment header write, leaving the file as it would be on disk then: a short
 * write of the "free" header (disk full), or after the complete header write
 * but before its patch to "moof" (a crash). */
struct cut_writer {
	struct serializer *inner;
	unsigned free_headers;   /* fragment headers seen */
	unsigned target_header;  /* 1-based header to cut */
	size_t keep;             /* bytes of the header that reach the file */
	bool crash_after_header; /* let the whole header through, then stop before the patch */
	bool crashed;            /* the recording has ended; later calls write nothing */
	size_t header_size;      /* size of the target header write */
};

static size_t cut_writer_write(void *param, const void *data, size_t size)
{
	struct cut_writer *w = param;
	const uint8_t *bytes = data;
	if (w->crashed)
		return 0;
	if (size > 16 && memcmp(bytes + 4, "free", 4) == 0) {
		w->free_headers++;
		if (w->free_headers == w->target_header) {
			w->header_size = size;
			if (w->crash_after_header) {
				const size_t written = w->inner->write(w->inner->data, data, size);
				w->crashed = true;
				return written;
			}
			const size_t keep = w->keep < size ? w->keep : size;
			const size_t written = w->inner->write(w->inner->data, data, keep);
			w->crashed = true;
			return written;
		}
	}
	return w->inner->write(w->inner->data, data, size);
}

static int64_t cut_writer_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	struct cut_writer *w = param;
	if (w->crashed)
		return -1;
	return w->inner->seek(w->inner->data, offset, type);
}

static int64_t cut_writer_get_pos(void *param)
{
	struct cut_writer *w = param;
	return w->inner->get_pos(w->inner->data);
}

static void record_cut_file(const char *path, unsigned target_header, size_t keep, bool crash_after_header,
			    size_t *header_size)
{
	struct serializer file_s = {0};
	assert_true(file_output_serializer_init(&file_s, path));
	struct cut_writer w = {
		.inner = &file_s,
		.target_header = target_header,
		.keep = keep,
		.crash_after_header = crash_after_header,
	};
	struct serializer s = {
		.data = &w,
		.write = cut_writer_write,
		.seek = cut_writer_seek,
		.get_pos = cut_writer_get_pos,
	};

	memset(&counts, 0, sizeof(counts));
	struct workload work;
	memset(&work, 0, sizeof(work));
	work.gop = 30;
	work.mux = mp4_mux_create(NULL, &s, MP4_SKIP_FINALISATION, FLAVOR_MP4);
	assert_non_null(work.mux);
	work.mux->creation_time = 0xe0000000;
	while (!w.crashed) {
		assert_true(work.frame < 10000);
		submit_frame(&work);
	}
	assert_true(w.header_size > 16);
	mp4_mux_destroy(work.mux);
	file_output_serializer_free(&file_s);
	if (header_size)
		*header_size = w.header_size;
}

/* Checks that a cut file is the final file's prefix through `keep` bytes of
 * the header, with the header's type still `type`. */
static void assert_cut_file(const char *path, const uint8_t *full, size_t moof_offset, size_t keep, const char *type)
{
	size_t size = 0;
	uint8_t *cut = read_file_bytes(path, &size);
	assert_int_equal(size, moof_offset + keep);
	assert_memory_equal(cut, full, moof_offset);
	if (keep) {
		uint8_t *expect = bmalloc(keep);
		memcpy(expect, full + moof_offset, keep);
		const size_t type_bytes = keep < 8 ? keep : 8;
		if (type_bytes > 4)
			memcpy(expect + 4, type, type_bytes - 4);
		assert_memory_equal(cut + moof_offset, expect, keep);
		bfree(expect);
	}
	bfree(cut);
}

static bool cut_file_packets_match(const char *path, const char *reference_probe, const char *reference_demux)
{
	char *probe = NULL, *demux = NULL;
	bool ok = probe_packets(path, &probe) && probe && strcmp(probe, reference_probe) == 0;
	if (ok)
		ok = demux_packets(path, &demux) && demux && strcmp(demux, reference_demux) == 0;
	bfree(probe);
	bfree(demux);
	return ok;
}

static void a_cut_inside_a_fragment_header_keeps_the_earlier_fragments(void **state)
{
	(void)state;
	if (!have_ffmpeg_tools()) {
		print_message("ffprobe/ffmpeg not found: skipping the cut-file comparison\n");
		skip();
	}
	/* The external packet comparison needs an ffprobe that can read the file.
	 * The bundled Windows ffprobe (obs-deps, FFmpeg 8.1) cannot read the PCM
	 * (ipcm) fragmented MP4 this test writes: even the complete file fails to
	 * parse at its ipcm/chnl sample entry, so this is a tool limitation, not a
	 * cut regression. On Windows only the structural byte-prefix checks below
	 * run; the external comparison is exercised on Linux Tier 2. */
#ifdef _WIN32
	const bool external = false;
#else
	const bool external = true;
#endif

	/* Record the complete fragmented file and find its fourth fragment header. */
	struct serializer file_s = {0};
	assert_true(file_output_serializer_init(&file_s, FRAGMENTED_FILE));
	const unsigned fragments = record_with(&file_s, MP4_SKIP_FINALISATION, FLAVOR_MP4, 300);
	file_output_serializer_free(&file_s);
	assert_true(fragments >= 4);

	size_t file_size = 0;
	uint8_t *full = read_file_bytes(FRAGMENTED_FILE, &file_size);
	struct top_box boxes[64];
	const size_t box_count = find_top_boxes(full, file_size, boxes, 64);
	size_t moof_offset = 0, moof_size = 0;
	unsigned moofs = 0;
	for (size_t i = 0; i < box_count; i++) {
		if (strcmp(boxes[i].type, "moof") != 0)
			continue;
		if (++moofs == 4) {
			moof_offset = boxes[i].offset;
			moof_size = boxes[i].size;
			break;
		}
	}
	assert_int_equal(moofs, 4);
	assert_true(moof_size > 40);

	/* The reference is the file ending immediately before the header: the
	 * state when the header write starts. */
	record_cut_file(REFERENCE_FILE, 4, 0, false, NULL);
	assert_cut_file(REFERENCE_FILE, full, moof_offset, 0, "free");
	char *reference_probe = NULL, *reference_demux = NULL;
	bool ok = true;
	if (external) {
		assert_true(probe_packets(REFERENCE_FILE, &reference_probe));
		assert_non_null(reference_probe);
		assert_true(reference_probe[0]);
		assert_true(demux_packets(REFERENCE_FILE, &reference_demux));
		assert_non_null(reference_demux);
		assert_true(reference_demux[0]);
	}

	/* Cuts inside the header, including the old failure edges (40 bytes
	 * and the end). The file ends with a short "free" header write. */
	const size_t inside[] = {1, 4, 8, 16, 39, 40, 128, moof_size / 2, moof_size - 8, moof_size - 1};
	for (size_t i = 0; i < sizeof(inside) / sizeof(inside[0]); i++) {
		const size_t keep = inside[i];
		if (keep >= moof_size)
			continue;
		record_cut_file(CUT_FILE, 4, keep, false, NULL);
		assert_cut_file(CUT_FILE, full, moof_offset, keep, "free");
		if (external) {
			const bool same = cut_file_packets_match(CUT_FILE, reference_probe, reference_demux);
			print_message("cut %zu of %zu bytes into the fourth header: %s\n", keep, moof_size,
				      same ? "same packets as before the header" : "FAILED");
			ok = ok && same;
		}
	}

	/* At the end of the header before the patch: a complete free box and no
	 * mdat behind it. */
	size_t cut_header_size = 0;
	record_cut_file(CUT_FILE, 4, moof_size, true, &cut_header_size);
	assert_int_equal(cut_header_size, moof_size);
	assert_cut_file(CUT_FILE, full, moof_offset, moof_size, "free");
	if (external) {
		const bool free_end_ok = cut_file_packets_match(CUT_FILE, reference_probe, reference_demux);
		print_message("cut at the header end before the patch: %s\n",
			      free_end_ok ? "same packets as before the header" : "FAILED");
		ok = ok && free_end_ok;
	}

	/* And at the end of the header after the patch, as the final file would
	 * be if cut there. */
	assert_true(write_file_prefix(CUT_FILE, full, moof_offset + moof_size));
	if (external) {
		const bool moof_end_ok = cut_file_packets_match(CUT_FILE, reference_probe, reference_demux);
		print_message("cut at the header end after the patch: %s\n",
			      moof_end_ok ? "same packets as before the header" : "FAILED");
		ok = ok && moof_end_ok;
	}

	if (external) {
		bfree(reference_probe);
		bfree(reference_demux);
	}
	bfree(full);
	assert_true(ok);
	if (!external)
		print_message("external packet comparison skipped on this host; structural cut checks passed\n");
}

/* ------------------------------------------------------------------------ */
/* #8032: the seek/write cost over the buffered file serializer             */

#define COST_CHUNK_SIZE ((size_t)1 << 20) /* buffered_file_serializer default */
#define COST_MAX_OPS 8192

struct cost_op {
	uint64_t offset;
	size_t size;
	bool patch; /* the four-byte "moof" type patch */
};

struct cost_log {
	struct serializer *inner;
	size_t writes;
	size_t seeks;
	size_t patches;
	size_t bytes;
	struct cost_op ops[COST_MAX_OPS];
	size_t num_ops;
	uint64_t next_pos;
};

static size_t cost_log_write(void *param, const void *data, size_t size)
{
	struct cost_log *r = param;
	const uint8_t *bytes = data;
	const bool patch = size == 4 && memcmp(bytes, "moof", 4) == 0;
	assert_true(r->num_ops < COST_MAX_OPS);
	r->ops[r->num_ops++] = (struct cost_op){.offset = r->next_pos, .size = size, .patch = patch};
	r->writes++;
	r->bytes += size;
	if (patch)
		r->patches++;
	const size_t written = r->inner->write(r->inner->data, data, size);
	r->next_pos += written;
	return written;
}

static int64_t cost_log_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	struct cost_log *r = param;
	const int64_t pos = r->inner->seek(r->inner->data, offset, type);
	r->seeks++;
	if (pos >= 0)
		r->next_pos = (uint64_t)pos;
	return pos;
}

static int64_t cost_log_get_pos(void *param)
{
	struct cost_log *r = param;
	return r->inner->get_pos(r->inner->data);
}

struct buffered_simulation {
	size_t flushes; /* fwrite calls the writer thread makes */
	size_t seeks;   /* underlying file seeks */
	size_t bytes;   /* bytes the writer thread writes */
};

/* Replays the queued writes the way buffered_file_serializer's writer thread
 * coalesces them: contiguous writes join one chunk, a write at another offset
 * flushes the chunk and seeks, and a full chunk flushes. With `drop_patches`
 * the four-byte moof patches are left out, which is the contiguous order
 * before #8032. */
static void simulate_buffered_writer(const struct cost_log *log, size_t chunk_size, bool drop_patches,
				     struct buffered_simulation *sim)
{
	memset(sim, 0, sizeof(*sim));
	uint64_t current = 0; /* where the next contiguous byte goes */
	size_t chunk = 0;

	for (size_t i = 0; i < log->num_ops; i++) {
		const struct cost_op *op = &log->ops[i];
		if (drop_patches && op->patch)
			continue;
		uint64_t offset = op->offset;
		size_t remaining = op->size;

		while (remaining) {
			const size_t piece = remaining < chunk_size ? remaining : chunk_size;
			if (offset != current) {
				if (chunk) {
					sim->flushes++;
					sim->bytes += chunk;
					chunk = 0;
				}
				sim->seeks++;
				current = offset;
			}
			if (chunk + piece > chunk_size) {
				sim->flushes++;
				sim->bytes += chunk;
				chunk = 0;
			}
			chunk += piece;
			current += piece;
			offset += piece;
			remaining -= piece;
		}
	}
	if (chunk) {
		sim->flushes++;
		sim->bytes += chunk;
	}
}

static void the_buffered_writer_cost_is_reported_per_fragment(void **state)
{
	(void)state;

	/* The same fragmented file recorded into memory as the byte reference. */
	struct sink memory = {0};
	struct serializer memory_s = {
		.data = &memory,
		.write = sink_write,
		.seek = sink_seek,
		.get_pos = sink_get_pos,
	};
	const unsigned memory_fragments = record_with(&memory_s, MP4_SKIP_FINALISATION, FLAVOR_MP4, 300);

	/* The muxer over the real buffered file serializer. */
	struct serializer buffered = {0};
	assert_true(buffered_file_serializer_init(&buffered, BUFFERED_FILE, 0, 0));
	struct cost_log *log = bzalloc(sizeof(*log));
	log->inner = &buffered;
	struct serializer cost_s = {
		.data = log,
		.write = cost_log_write,
		.seek = cost_log_seek,
		.get_pos = cost_log_get_pos,
	};
	const unsigned fragments = record_with(&cost_s, MP4_SKIP_FINALISATION, FLAVOR_MP4, 300);
	buffered_file_serializer_free(&buffered);

	assert_int_equal(fragments, memory_fragments);
	assert_true(fragments >= 4);
	assert_int_equal(log->seeks, 2u * fragments);
	assert_int_equal(log->patches, fragments);
	/* The file's bytes plus the four-byte patch written over each header. */
	assert_int_equal(log->bytes, memory.num + 4u * fragments);

	size_t buffered_size = 0;
	uint8_t *buffered_bytes = read_file_bytes(BUFFERED_FILE, &buffered_size);
	assert_int_equal(buffered_size, memory.num);
	assert_memory_equal(buffered_bytes, memory.buf, memory.num);
	bfree(buffered_bytes);

	struct buffered_simulation with_fix, contiguous;
	simulate_buffered_writer(log, COST_CHUNK_SIZE, false, &with_fix);
	simulate_buffered_writer(log, COST_CHUNK_SIZE, true, &contiguous);

	print_message("%u fragments: %zu serializer writes (%zu bytes), %zu seeks, %zu moof patches\n", fragments,
		      log->writes, log->bytes, log->seeks, log->patches);
	print_message("extra per fragment: %.2f seeks, %.2f four-byte writes\n", (double)log->seeks / fragments,
		      (double)log->patches / fragments);
	print_message("buffered writer (%zu KiB chunks): %zu flushes (%zu bytes), %zu file seeks; "
		      "contiguous header order: %zu flushes (%zu bytes), %zu file seeks\n",
		      COST_CHUNK_SIZE / 1024, with_fix.flushes, with_fix.bytes, with_fix.seeks, contiguous.flushes,
		      contiguous.bytes, contiguous.seeks);
	print_message("extra per fragment over the buffered writer: %.2f flushes, %.2f file seeks\n",
		      (double)(with_fix.flushes - contiguous.flushes) / fragments,
		      (double)(with_fix.seeks - contiguous.seeks) / fragments);

	assert_int_equal(contiguous.seeks, 0);
	assert_int_equal(with_fix.seeks, 2u * fragments);
	assert_int_equal(with_fix.flushes - contiguous.flushes, 2u * fragments);

	bfree(log);
	bfree(memory.buf);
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
	for (size_t i = 0; i < sizeof(scratch_files) / sizeof(scratch_files[0]); i++)
		os_unlink(scratch_files[i]);
	if (os_mkdirs(SCRATCH_DIR) == MKDIR_ERROR)
		return -1;
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	for (size_t i = 0; i < sizeof(scratch_files) / sizeof(scratch_files[0]); i++)
		os_unlink(scratch_files[i]);
	os_rmdir(SCRATCH_DIR);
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
		cmocka_unit_test(the_finalised_file_is_identical_to_a_direct_moof_write),
		cmocka_unit_test(a_cut_inside_a_fragment_header_keeps_the_earlier_fragments),
		cmocka_unit_test(the_buffered_writer_cost_is_reported_per_fragment),
		cmocka_unit_test(the_final_moov_is_reserved_once),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
