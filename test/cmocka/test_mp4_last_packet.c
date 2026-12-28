/* The Hybrid MP4/MOV muxer writes every packet it was given, also the last one
 * of a track (#7883): a track can have a single packet left when the
 * recording stops, for example right after a keyframe.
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

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/serializer.h>

#define FPS 60
#define GOP 30
#define SAMPLE_RATE 48000
#define AUDIO_FRAME 1024

struct stub_encoder {
	enum obs_encoder_type type;
	const char *codec;
	char tag; /* starts the payload of its packets */
	const uint8_t *extra;
	size_t extra_size;
};

static const uint8_t avc_header[] = {
	0, 0, 0, 1, 0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x50, /* SPS */
	0, 0, 0, 1, 0x68, 0xeb, 0xe3, 0xcb,                         /* PPS */
};
static const uint8_t aac_header[] = {0x11, 0x90};

static struct stub_encoder video = {OBS_ENCODER_VIDEO, "h264", 'V', avc_header, sizeof(avc_header)};
static struct stub_encoder audio = {OBS_ENCODER_AUDIO, "aac", 'A', aac_header, sizeof(aac_header)};

static struct stub_encoder *stub(const obs_encoder_t *enc)
{
	return (struct stub_encoder *)(uintptr_t)enc;
}

static const struct video_output_info stub_video_info = {
	.fps_num = FPS,
	.fps_den = 1,
	.colorspace = VIDEO_CS_709,
	.range = VIDEO_RANGE_PARTIAL,
};
static const struct audio_output_info stub_audio_info = {
	.samples_per_sec = SAMPLE_RATE,
	.speakers = SPEAKERS_STEREO,
};

static obs_encoder_t *stub_output_video(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&video : NULL;
}

static obs_encoder_t *stub_output_audio(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&audio : NULL;
}

static bool stub_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	*data = (uint8_t *)(uintptr_t)stub(enc)->extra;
	*size = stub(enc)->extra_size;
	return true;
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
#define obs_encoder_get_name(enc) ((enc) ? stub(enc)->codec : NULL)
#define obs_encoder_get_id(enc) (stub(enc)->codec)
#define obs_encoder_get_settings(enc) ((void)(enc), (obs_data_t *)NULL)
#define obs_encoder_get_extra_data stub_extra_data
#define obs_encoder_get_width(enc) ((void)(enc), 1920u)
#define obs_encoder_get_height(enc) ((void)(enc), 1080u)
#define obs_encoder_get_sample_rate(enc) ((void)(enc), (uint32_t)SAMPLE_RATE)
#define obs_encoder_get_frame_size(enc) ((void)(enc), (size_t)AUDIO_FRAME)
#define obs_encoder_video(enc) ((void)(enc), (video_t *)NULL)
#define obs_encoder_audio(enc) ((void)(enc), (audio_t *)NULL)
#define video_output_get_info(output) ((void)(output), &stub_video_info)
#define audio_output_get_info(output) ((void)(output), &stub_audio_info)
#define audio_output_get_channels(output) ((void)(output), (size_t)2)
#define audio_output_get_sample_rate(output) ((void)(output), (uint32_t)SAMPLE_RATE)
#define obs_get_version_string() "1.2.3"

#include "plugins/obs-outputs/build/obs-outputs-mp4-mux.pch.h"

#include "plugins/obs-outputs/mp4-mux.c.h"

/* ------------------------------------------------------------------------ */
/* The file, in memory. The muxer seeks back to its header when it finalises, so
 * unlike the array serializer this reports the position and not the size. */

struct sink {
	uint8_t *buf;
	size_t num;
	size_t pos;
};

static size_t sink_write(void *param, const void *data, size_t size)
{
	struct sink *f = param;

	if (f->pos + size > f->num) {
		f->num = f->pos + size;
		f->buf = brealloc(f->buf, f->num);
	}
	memcpy(f->buf + f->pos, data, size);
	f->pos += size;
	return size;
}

static int64_t sink_seek(void *param, int64_t offset, enum serialize_seek_type type)
{
	struct sink *f = param;

	assert_int_equal(type, SERIALIZE_SEEK_START);
	assert_true(offset >= 0 && (size_t)offset <= f->num);
	f->pos = (size_t)offset;
	return offset;
}

static int64_t sink_get_pos(void *param)
{
	return (int64_t)((struct sink *)param)->pos;
}

static struct serializer sink_serializer(struct sink *file)
{
	return (struct serializer){.data = file, .write = sink_write, .seek = sink_seek, .get_pos = sink_get_pos};
}

/* ------------------------------------------------------------------------ */

/* What the test looks for in the file: the end of packet `n` of `tag`. */
static void marker(uint8_t out[8], char tag, int n)
{
	const uint8_t bytes[8] = {(uint8_t)tag, 'p', 'k', 't', (uint8_t)(0x40 + n / 16), (uint8_t)(0x40 + n % 16),
				  'e',          'n'};
	memcpy(out, bytes, sizeof(bytes));
}

static void submit(struct mp4_mux *mux, struct stub_encoder *enc, int n)
{
	const bool is_video = enc == &video;
	const bool key = !is_video || n % GOP == 0;
	const int32_t den = is_video ? FPS : SAMPLE_RATE;
	const int64_t pts = is_video ? n : (int64_t)n * AUDIO_FRAME;
	uint8_t data[13] = {0, 0, 0, 1, key ? 0x65 : 0x41};

	marker(data + 5, enc->tag, n);

	/* refcounted packet data, as obs_encoder_packet_create_instance makes */
	long *refs = bmalloc(sizeof(long) + sizeof(data));
	*refs = 1;
	memcpy(refs + 1, data, sizeof(data));

	struct encoder_packet pkt = {
		.data = (uint8_t *)(refs + 1),
		.size = sizeof(data),
		.pts = pts,
		.dts = pts,
		.timebase_num = 1,
		.timebase_den = den,
		.type = enc->type,
		.keyframe = key,
		.encoder = (obs_encoder_t *)enc,
	};
	pkt.dts_usec = pkt.dts * 1000000 / den;
	pkt.sys_dts_usec = pkt.dts_usec;

	assert_true(mp4_mux_submit_packet(mux, &pkt));
	obs_encoder_packet_release(&pkt);
}

/* A frame without audio, as an encoder with two B-frames sends it: the packets
 * of frames 0, 3, 1, 2, 6, 4, 5, ... with decoding times from -2. */
static int b_frame_pts(int n)
{
	if (n == 0)
		return 0;
	return n % 3 == 1 ? n + 2 : n - 1;
}

static void submit_frame(struct mp4_mux *mux, int n, bool b_frames)
{
	uint8_t data[13] = {0, 0, 0, 1, n == 0 ? 0x65 : 0x41};

	marker(data + 5, video.tag, n);

	long *refs = bmalloc(sizeof(long) + sizeof(data));
	*refs = 1;
	memcpy(refs + 1, data, sizeof(data));

	struct encoder_packet pkt = {
		.data = (uint8_t *)(refs + 1),
		.size = sizeof(data),
		.pts = b_frames ? b_frame_pts(n) : n,
		.dts = b_frames ? n - 2 : n,
		.timebase_num = 1,
		.timebase_den = FPS,
		.type = OBS_ENCODER_VIDEO,
		.keyframe = n == 0,
		.encoder = (obs_encoder_t *)&video,
	};
	pkt.dts_usec = pkt.dts * 1000000 / FPS;
	pkt.sys_dts_usec = pkt.dts_usec;

	assert_true(mp4_mux_submit_packet(mux, &pkt));
	obs_encoder_packet_release(&pkt);
}

/* Submits in the order of the packets' times, video first. */
static void submit_all(struct mp4_mux *mux, int frames, int audio_packets)
{
	int v = 0, a = 0;

	while (v < frames || a < audio_packets) {
		const bool video_next = v < frames && (a >= audio_packets ||
						       (int64_t)v * SAMPLE_RATE <= (int64_t)a * AUDIO_FRAME * FPS);
		if (video_next)
			submit(mux, &video, v++);
		else
			submit(mux, &audio, a++);
	}
}

static int missing(const struct sink *file, char tag, int count)
{
	int lost = 0;

	for (int n = 0; n < count; n++) {
		uint8_t bytes[8];
		bool found = false;

		marker(bytes, tag, n);
		for (size_t i = 0; i + sizeof(bytes) <= file->num && !found; i++)
			found = memcmp(file->buf + i, bytes, sizeof(bytes)) == 0;
		if (!found) {
			print_error("  %s packet %d of %d is not in the file\n", tag == 'V' ? "video" : "audio", n,
				    count);
			lost++;
		}
	}
	return lost;
}

static int count_text(const struct sink *file, const char *text)
{
	const size_t len = strlen(text);
	int count = 0;

	for (size_t i = 0; i + len <= file->num; i++)
		count += memcmp(file->buf + i, text, len) == 0;
	return count;
}

/* The durations in the version 0 mdhd of the last `count` tracks, which are
 * those of the full moov: video, audio, and chapters if there are any. */
static void read_durations(const struct sink *file, uint32_t *durations, size_t count)
{
	size_t left = count;

	assert_true(file->num > 24);
	for (size_t i = file->num - 24; i > 0 && left; i--) {
		if (memcmp(file->buf + i, "mdhd", 4) != 0)
			continue;
		/* version and flags, creation and modification time, timescale */
		const uint8_t *p = file->buf + i + 4 + 4 + 8 + 4;
		durations[--left] = (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
	}
	assert_int_equal(left, 0);
}

struct recording {
	const char *name;
	int frames;
	int audio_packets;
};

/* The first fragment is written with the first packet after frame 30, a
 * keyframe at 0.5 s, and audio packet 24 at 0.512 s have arrived. */
static const struct recording recordings[] = {
	{"two or more packets left in each track", 32, 27},
	{"only a keyframe left in the video track", 31, 26},
	{"only one packet left in the audio track", 32, 25},
	{"one packet in each track", 1, 1},
};

static void every_packet_is_in_the_file(void **state)
{
	(void)state;
	int lost = 0;
	bool right_durations = true;

	for (int mode = 0; mode < 4; mode++) {
		const enum mp4_flavor flavor = mode & 1 ? FLAVOR_MOV : FLAVOR_MP4;
		const int flags = mode & 2 ? MP4_SKIP_FINALISATION : 0;

		for (size_t i = 0; i < sizeof(recordings) / sizeof(recordings[0]); i++) {
			const struct recording *r = &recordings[i];
			struct sink file = {0};
			struct serializer s = sink_serializer(&file);

			struct mp4_mux *mux = mp4_mux_create(NULL, &s, (enum mp4_mux_flags)flags, flavor);
			submit_all(mux, r->frames, r->audio_packets);
			assert_true(mp4_mux_finalise(mux));

			print_message("%s%s, %s\n", flavor == FLAVOR_MOV ? "mov" : "mp4", flags ? ", fragmented" : "",
				      r->name);
			lost += missing(&file, 'V', r->frames) + missing(&file, 'A', r->audio_packets);

			/* A fragmented file has its durations in the fragments. */
			if (!flags) {
				uint32_t d[2] = {0};
				const uint32_t v = (uint32_t)r->frames;
				const uint32_t a = (uint32_t)r->audio_packets * AUDIO_FRAME;

				read_durations(&file, d, 2);
				if (d[0] != v || d[1] != a) {
					print_error("  durations %u and %u, expected %u and %u\n", d[0], d[1], v, a);
					right_durations = false;
				}
			}

			mp4_mux_destroy(mux);
			bfree(file.buf);
		}
	}
	assert_int_equal(lost, 0);
	assert_true(right_durations);
	assert_int_equal(bnum_allocs(), 0);
}

/* The muxer ends the chapter track with a sample "Dummy", which gives the last
 * chapter its duration. It must not become a chapter of a file that has none. */
struct chapters {
	const char *name;
	int frames;
	int audio_packets;
	const char *names[2];
	int64_t usec[2];
	int samples;       /* of the chapter track, with the one at 0 and the last one */
	uint32_t duration; /* of the chapter track, in ms */
};

/* 26 audio packets last 554 ms. */
static const struct chapters chapter_cases[] = {
	{"no chapter", 31, 26, {NULL}, {0}, 0, 0},
	{"a refused chapter", 31, 26, {"First"}, {-1}, 0, 0},
	{"one chapter at 0", 31, 26, {"First"}, {0}, 2, 554 + 554},
	{"one chapter later", 31, 26, {"Second"}, {200000}, 3, 554 + 354},
	{"a chapter at the last packet", 31, 26, {"Second", "Third"}, {200000, 500000}, 4, 554 + 54},
};

static void the_chapters_stay_the_same(void **state)
{
	(void)state;

	for (int mode = 0; mode < 4; mode++) {
		const enum mp4_flavor flavor = mode & 1 ? FLAVOR_MOV : FLAVOR_MP4;
		const int flags = mode & 2 ? MP4_SKIP_FINALISATION : 0;

		for (size_t i = 0; i < sizeof(chapter_cases) / sizeof(chapter_cases[0]); i++) {
			const struct chapters *c = &chapter_cases[i];
			struct sink file = {0};
			struct serializer s = sink_serializer(&file);
			struct mp4_mux *mux = mp4_mux_create(NULL, &s, (enum mp4_mux_flags)flags, flavor);

			print_message("%s%s, %s\n", flavor == FLAVOR_MOV ? "mov" : "mp4", flags ? ", fragmented" : "",
				      c->name);
			submit_all(mux, c->frames, c->audio_packets);
			for (size_t n = 0; n < 2 && c->names[n]; n++)
				assert_int_equal(mp4_mux_add_chapter(mux, c->usec[n], c->names[n]), c->usec[n] >= 0);
			assert_true(mp4_mux_finalise(mux));

			/* Every sample of a chapter track ends with this. */
			assert_int_equal(count_text(&file, "encd"), c->samples);
			assert_int_equal(count_text(&file, "Dummy"), c->samples ? 1 : 0);
			for (size_t n = 0; n < 2 && c->names[n]; n++)
				assert_int_equal(count_text(&file, c->names[n]), c->usec[n] >= 0);
			if (c->samples && !flags) {
				uint32_t d[3];
				read_durations(&file, d, 3);
				assert_int_equal(d[2], c->duration);
			}

			mp4_mux_destroy(mux);
			bfree(file.buf);
		}
	}
	assert_int_equal(bnum_allocs(), 0);
}

static uint32_t read_u32(const uint8_t *p)
{
	return (uint32_t)p[0] << 24 | (uint32_t)p[1] << 16 | (uint32_t)p[2] << 8 | p[3];
}

/* The sample durations in the last stts box, which is that of the chapters. */
static size_t read_chapter_lengths(const struct sink *file, uint32_t *lengths, size_t max)
{
	size_t pos = file->num - 16;

	while (pos > 0 && memcmp(file->buf + pos, "stts", 4) != 0)
		pos--;
	assert_true(pos > 0);

	const uint8_t *p = file->buf + pos + 8;
	size_t num = 0;
	for (uint32_t entries = read_u32(p); entries; entries--) {
		p += 8;
		for (uint32_t count = read_u32(p - 4); count; count--) {
			assert_true(num < max);
			lengths[num++] = read_u32(p);
		}
	}
	return num;
}

/* Where the sample of a chapter's name is: its length in 2 bytes, then the text. */
static size_t chapter_name_pos(const struct sink *file, const char *name)
{
	const size_t len = strlen(name);

	for (size_t pos = 0; pos + 2 + len <= file->num; pos++) {
		const uint8_t *p = file->buf + pos;
		if (p[0] == 0 && p[1] == len && memcmp(p + 2, name, len) == 0)
			return pos;
	}
	return 0;
}

/* A chapter has the presentation time of its frame. That is past the end of the
 * chapter track, which was the sum of the frame durations, for a frame that is
 * shown after the last one decoded, and for the frame that ends the recording
 * and is not written (#7887). */
struct late_chapter {
	const char *name;
	bool b_frames;
	int frame; /* that "Late" is at; 37 frames are written */
};

static const struct late_chapter late_chapters[] = {
	{"third-last frame", false, 34},
	{"second-last frame", false, 35},
	{"last frame", false, 36},
	{"frame after the last", false, 37},
	{"fourth-last frame, B-frames", true, 33},
	{"third-last frame, B-frames", true, 34},
	{"second-last frame, B-frames", true, 35},
	{"last frame, B-frames", true, 36},
	{"frame after the last, B-frames", true, 39},
};

static void a_late_chapter_has_a_length(void **state)
{
	(void)state;
	const int frames = 37;
	int wrong = 0;

	for (int mov = 0; mov < 2; mov++) {
		for (size_t i = 0; i < sizeof(late_chapters) / sizeof(late_chapters[0]); i++) {
			const struct late_chapter *c = &late_chapters[i];
			/* From the decoding time of the first packet, as mp4_pkt_callback() */
			const int first = c->b_frames ? -2 : 0;
			const int64_t early = (int64_t)(10 - first) * 1000000 / FPS;
			const int64_t late = (int64_t)(c->frame - first) * 1000000 / FPS;
			const int64_t video_end = (int64_t)frames * 1000 / FPS;
			/* The last chapter lasts 1 ms at least: ffprobe does not list one of 0 ms. */
			const int64_t end = late / 1000 >= video_end ? late / 1000 + 1 : video_end;
			struct sink file = {0};
			struct serializer s = sink_serializer(&file);
			struct mp4_mux *mux = mp4_mux_create(NULL, &s, 0, mov ? FLAVOR_MOV : FLAVOR_MP4);

			for (int n = 0; n < frames; n++)
				submit_frame(mux, n, c->b_frames);
			assert_true(mp4_mux_add_chapter(mux, early, "Early"));
			assert_true(mp4_mux_add_chapter(mux, late, "Late"));
			assert_true(mp4_mux_finalise(mux));

			const size_t early_pos = chapter_name_pos(&file, "Early");
			assert_true(early_pos > 0);
			assert_true(chapter_name_pos(&file, "Late") > early_pos);

			/* Start, Early, Late and the marker at the end */
			uint32_t d[4];
			assert_int_equal(read_chapter_lengths(&file, d, 4), 4);
			if (d[0] != early / 1000 || d[1] != late / 1000 - early / 1000 || d[2] != end - late / 1000) {
				print_error("  %s, %s: lengths %u, %u, %u\n", mov ? "mov" : "mp4", c->name, d[0], d[1],
					    d[2]);
				wrong++;
			}

			mp4_mux_destroy(mux);
			bfree(file.buf);
		}
	}
	assert_int_equal(wrong, 0);
	assert_int_equal(bnum_allocs(), 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(every_packet_is_in_the_file),
		cmocka_unit_test(the_chapters_stay_the_same),
		cmocka_unit_test(a_late_chapter_has_a_length),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
