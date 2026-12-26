/* An encoder's header data that no codec header can be built from (#7862).
 *
 * The Hybrid MP4/MOV muxer wrote an empty configuration box, or for HEVC one
 * whose size covers the boxes behind it. It writes a valid record without
 * parameter sets now, for AV1 no box, and says so once for each track of a
 * file. ffmpeg refuses the whole file, with its other tracks, if an H.264 or
 * HEVC track has no box or an empty one.
 *
 * The muxer's source is built into this file with its encoder and output
 * queries sent to the stubs below, so the test needs no obs_startup(). It uses
 * only the functions of mp4-mux.h. FFmpeg's libraries play the files. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
/* Before cmocka.h, which otherwise typedefs a 32-bit uintptr_t with the
 * Apple SDK. */
#include <stdint.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/log.h>

#include <obs.h>
#include <obs-avc.h>
#include <obs-hevc.h>
#include <obs-module.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/serializer.h>

#include "codec-header-fixture.h"

#define FPS 60
#define GOP 30
#define SAMPLE_RATE 48000
#define AUDIO_FRAME 1024

struct stub_encoder {
	enum obs_encoder_type type;
	const char *codec;
	const struct header_case *header; /* or AAC */
};

static struct stub_encoder videos[2] = {{OBS_ENCODER_VIDEO, NULL, NULL}, {OBS_ENCODER_VIDEO, NULL, NULL}};
static struct stub_encoder aac = {OBS_ENCODER_AUDIO, "aac", NULL};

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
	return idx < 2 ? (obs_encoder_t *)&videos[idx] : NULL;
}

static obs_encoder_t *stub_output_audio(const obs_output_t *output, size_t idx)
{
	(void)output;
	return idx == 0 ? (obs_encoder_t *)&aac : NULL;
}

static bool stub_extra_data(const obs_encoder_t *enc, uint8_t **data, size_t *size)
{
	static uint8_t aac_header[] = {0x11, 0x90};

	*data = aac_header;
	*size = sizeof(aac_header);
	if (stub(enc)->header)
		*data = (uint8_t *)(uintptr_t)header_data(stub(enc)->header, size);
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

static int errors;

static void count_errors(int level, const char *format, va_list args, void *param)
{
	(void)format;
	(void)args;
	(void)param;
	errors += level == LOG_ERROR;
}

static void submit(struct mp4_mux *mux, struct stub_encoder *enc, int n, bool keyframe, const uint8_t *data,
		   size_t size)
{
	const bool is_video = enc->type == OBS_ENCODER_VIDEO;
	const int32_t den = is_video ? FPS : SAMPLE_RATE;
	const int64_t pts = is_video ? n : (int64_t)n * AUDIO_FRAME;

	/* refcounted packet data, see obs_encoder_packet_release() */
	long *refs = bmalloc(sizeof(long) + size);
	*refs = 1;
	memcpy(refs + 1, data, size);

	struct encoder_packet pkt = {
		.data = (uint8_t *)(refs + 1),
		.size = size,
		.pts = pts,
		.dts = pts,
		.timebase_num = 1,
		.timebase_den = den,
		.type = enc->type,
		.keyframe = keyframe,
		.encoder = (obs_encoder_t *)enc,
	};
	pkt.dts_usec = pkt.dts * 1000000 / den;
	pkt.sys_dts_usec = pkt.dts_usec;

	assert_true(mp4_mux_submit_packet(mux, &pkt));
	obs_encoder_packet_release(&pkt);
}

/* A frame that no decoder is needed for. */
static void submit_mark(struct mp4_mux *mux, struct stub_encoder *enc, int n, int gop)
{
	uint8_t data[32];
	const size_t size = marked_frame(enc->codec, data);

	submit(mux, enc, n, n % gop == 0, data, size);
}

/* All sound up to a video frame: silence. Returns the number of the next one. */
static int submit_sound(struct mp4_mux *mux, int sound, int frame)
{
	static const uint8_t silence[] = {0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c};

	for (; (int64_t)sound * AUDIO_FRAME * FPS <= (int64_t)frame * SAMPLE_RATE; sound++)
		submit(mux, &aac, sound, true, silence, sizeof(silence));
	return sound;
}

static uint32_t box_size(const uint8_t *box)
{
	return (uint32_t)box[0] << 24 | (uint32_t)box[1] << 16 | (uint32_t)box[2] << 8 | box[3];
}

/* The box `type` among the boxes from `at` to `end`, which have to fit exactly,
 * or NULL. */
static const uint8_t *find_box(const uint8_t *at, const uint8_t *end, const char *type, const uint8_t *after)
{
	const uint8_t *found = NULL;

	while (at < end) {
		assert_true(end - at >= 8);
		const uint32_t size = box_size(at);
		assert_true(size >= 8 && size <= (size_t)(end - at));
		if (!found && at > after && memcmp(at + 4, type, 4) == 0)
			found = at;
		at += size;
	}
	return found;
}

/* The boxes in the sample description of video track `idx`. */
static const uint8_t *sample_entry_boxes(const struct sink *file, int idx, const uint8_t **end)
{
	static const char *const path[] = {"mdia", "minf", "stbl", "stsd"};
	const uint8_t *box = find_box(file->buf, file->buf + file->num, "moov", NULL);
	assert_non_null(box);
	const uint8_t *trak = NULL;

	for (int i = 0; i <= idx; i++) {
		trak = find_box(box + 8, box + box_size(box), "trak", trak);
		assert_non_null(trak);
	}
	for (size_t i = 0; i < 4; i++) {
		trak = find_box(trak + 8, trak + box_size(trak), path[i], NULL);
		assert_non_null(trak);
	}
	/* version, flags and the number of entries, which is 1 */
	const uint8_t *entry = trak + 8 + 8;
	*end = entry + box_size(entry);
	assert_ptr_equal(*end, trak + box_size(trak));
	return entry + 8 + 78;
}

enum config { CONFIG_WRONG, CONFIG_NONE, CONFIG_NO_SETS, CONFIG_FULL };
static const char *const config_names[] = {"a wrong configuration", "no configuration",
					   "a configuration without parameter sets", "a configuration"};

static enum config config_of(const struct sink *file, int idx)
{
	const char *codec = videos[idx].codec;
	const char *type = strcmp(codec, "h264") == 0 ? "avcC" : strcmp(codec, "hevc") == 0 ? "hvcC" : "av1C";
	const uint8_t *end;
	const uint8_t *boxes = sample_entry_boxes(file, idx, &end);
	const uint8_t *config = find_box(boxes, end, type, NULL);

	assert_non_null(find_box(boxes, end, "colr", NULL));
	assert_non_null(find_box(boxes, end, "pasp", NULL));
	if (!config)
		return CONFIG_NONE;

	/* the first byte of every record is its version, with a marker for AV1 */
	const size_t size = box_size(config) - 8;
	const uint8_t *record = config + 8;
	if (size < 4 || record[0] != (strcmp(codec, "av1") == 0 ? 0x81 : 1))
		return CONFIG_WRONG;
	/* 4 bytes for the length of a unit, as in every packet, and no sets */
	if (strcmp(codec, "h264") == 0 && size == 7 && record[4] == 0xff && record[5] == 0xe0 && record[6] == 0)
		return CONFIG_NO_SETS;
	if (strcmp(codec, "hevc") == 0 && size == 23 && (record[21] & 3) == 3 && record[22] == 0)
		return CONFIG_NO_SETS;
	return CONFIG_FULL;
}

/* Records three fragments with `first` and `second` as the video tracks. */
static int check(const struct header_case *first, const struct header_case *second, int mode, bool usable)
{
	const long allocs = bnum_allocs();
	const enum mp4_flavor flavor = mode & 1 ? FLAVOR_MOV : FLAVOR_MP4;
	const int flags = mode & 2 ? MP4_SKIP_FINALISATION : 0;
	const int tested = second == &usable_headers[0] ? 0 : 1;
	struct sink file = {0};
	struct serializer s = sink_serializer(&file);

	videos[0].header = first;
	videos[1].header = second;
	for (int i = 0; i < 2; i++)
		videos[i].codec = videos[i].header->codec;
	errors = 0;

	struct mp4_mux *mux = mp4_mux_create(NULL, &s, (enum mp4_mux_flags)flags, flavor);
	for (int frame = 0, sound = 0; frame < 3 * GOP; frame++) {
		submit_mark(mux, &videos[0], frame, GOP);
		submit_mark(mux, &videos[1], frame, GOP);
		sound = submit_sound(mux, sound, frame);
	}
	assert_true(mp4_mux_finalise(mux));
	mp4_mux_destroy(mux);

	const struct header_case *c = tested ? second : first;
	const enum config wanted = usable ? CONFIG_FULL : strcmp(c->codec, "av1") == 0 ? CONFIG_NONE : CONFIG_NO_SETS;
	const enum config config = config_of(&file, tested);
	const bool other = config_of(&file, !tested) == CONFIG_FULL;
	const bool right = config == wanted && other && errors == (usable ? 0 : 1);
	if (!right) {
		print_error("%s%s, %s, %s, track %d: %s, the other track %s, %d errors logged\n",
			    flavor == FLAVOR_MOV ? "mov" : "mp4", flags ? ", fragmented" : "", c->codec, c->name,
			    tested, config_names[config], other ? "is right" : "has none", errors);
	}
	bfree(file.buf);
	assert_int_equal(bnum_allocs(), allocs);
	return right ? 0 : 1;
}

static int check_all(const struct header_case *cases, size_t num, bool usable)
{
	int wrong = 0;

	for (int mode = 0; mode < 4; mode++) {
		for (size_t i = 0; i < num; i++) {
			wrong += check(&cases[i], &usable_headers[0], mode, usable);
			wrong += check(&usable_headers[1], &cases[i], mode, usable);
		}
	}
	return wrong;
}

static void usable_headers_are_in_the_file(void **state)
{
	(void)state;
	assert_int_equal(check_all(usable_headers + 1, CASES(usable_headers) - 1, true), 0);
}

static void an_unusable_header_leaves_no_wrong_box(void **state)
{
	(void)state;
	assert_int_equal(check_all(unusable_headers, CASES(unusable_headers), false), 0);
}

/* ------------------------------------------------------------------------ */
/* The same with FFmpeg as the player. */

#define STREAM_FRAMES 3

/* The frames of x264_main.h264, with their start codes. */
static struct {
	const uint8_t *data;
	size_t size;
} frames[STREAM_FRAMES];

static const struct header_case *find_frames(void)
{
	static const struct header_case stream = {.name = "x264", .codec = "h264", .file = "x264_main.h264"};
	size_t size;
	const uint8_t *data = header_data(&stream, &size);
	int n = -1;

	for (size_t i = 0; i + 4 < size; i++) {
		if (data[i] || data[i + 1] || data[i + 2] != 1)
			continue;
		const int type = data[i + 3] & 31;
		/* the first slice of a picture starts with first_mb_in_slice 0 */
		if ((type == 1 || type == 5) && data[i + 4] & 0x80) {
			assert_true(++n < STREAM_FRAMES);
			frames[n].data = data + i;
		}
		if (n >= 0)
			frames[n].size = size - (size_t)(frames[n].data - data);
		if (n > 0)
			frames[n - 1].size = (size_t)(frames[n].data - frames[n - 1].data);
	}
	assert_int_equal(n, STREAM_FRAMES - 1);
	return &stream;
}

static int read_file(void *param, uint8_t *out, int size)
{
	struct sink *file = param;
	const size_t left = file->num - file->pos;
	const size_t num = left < (size_t)size ? left : (size_t)size;

	if (!num)
		return AVERROR_EOF;
	memcpy(out, file->buf + file->pos, num);
	file->pos += num;
	return (int)num;
}

static int64_t seek_file(void *param, int64_t offset, int whence)
{
	struct sink *file = param;

	if (whence == AVSEEK_SIZE)
		return (int64_t)file->num;
	if (whence != SEEK_SET || offset < 0 || (size_t)offset > file->num)
		return -1;
	file->pos = (size_t)offset;
	return offset;
}

static int decode(AVCodecContext *decoder, const AVPacket *packet)
{
	AVFrame *frame = av_frame_alloc();
	int num = 0;

	assert_non_null(frame);
	if (avcodec_send_packet(decoder, packet) == 0) {
		while (avcodec_receive_frame(decoder, frame) == 0)
			num++;
	}
	av_frame_free(&frame);
	return num;
}

/* Plays two streams of the file and counts their frames. Returns false if FFmpeg
 * refuses the file. */
static bool play(struct sink *file, const int streams[2], int counts[2])
{
	AVCodecContext *decoders[2] = {NULL, NULL};
	AVFormatContext *format = avformat_alloc_context();
	uint8_t *buffer = av_malloc(4096);
	AVIOContext *io = avio_alloc_context(buffer, 4096, 0, file, read_file, NULL, seek_file);

	assert_non_null(format);
	assert_non_null(io);
	file->pos = 0;
	format->pb = io;
	counts[0] = counts[1] = 0;

	/* frees the context if it fails */
	bool ok = avformat_open_input(&format, NULL, NULL, NULL) == 0;
	ok = ok && avformat_find_stream_info(format, NULL) >= 0;
	if (ok) {
		AVPacket *packet = av_packet_alloc();
		assert_non_null(packet);
		assert_int_equal(format->nb_streams, 3);

		for (int i = 0; i < 2; i++) {
			const AVCodecParameters *params = format->streams[streams[i]]->codecpar;
			const AVCodec *codec = avcodec_find_decoder(params->codec_id);
			decoders[i] = avcodec_alloc_context3(codec);
			assert_non_null(decoders[i]);
			assert_int_equal(avcodec_parameters_to_context(decoders[i], params), 0);
			decoders[i]->thread_count = 1;
			assert_int_equal(avcodec_open2(decoders[i], codec, NULL), 0);
		}
		while (av_read_frame(format, packet) == 0) {
			for (int i = 0; i < 2; i++) {
				if (packet->stream_index == streams[i])
					counts[i] += decode(decoders[i], packet);
			}
			av_packet_unref(packet);
		}
		for (int i = 0; i < 2; i++) {
			counts[i] += decode(decoders[i], NULL);
			avcodec_free_context(&decoders[i]);
		}
		av_packet_free(&packet);
	}
	avformat_close_input(&format);
	av_freep(&io->buffer);
	avio_context_free(&io);
	return ok;
}

/* The good video track and the sound of a file with a bad one. */
static int check_played(const struct header_case *stream, const struct header_case *bad, int bad_track, int mode)
{
	const enum mp4_flavor flavor = mode & 1 ? FLAVOR_MOV : FLAVOR_MP4;
	const int flags = mode & 2 ? MP4_SKIP_FINALISATION : 0;
	struct sink file = {0};
	struct serializer s = sink_serializer(&file);
	struct stub_encoder *good = &videos[!bad_track];
	const int num = 20 * STREAM_FRAMES;
	int sound = 0;

	videos[bad_track].header = bad;
	videos[bad_track].codec = bad->codec;
	good->header = stream;
	good->codec = stream->codec;

	struct mp4_mux *mux = mp4_mux_create(NULL, &s, (enum mp4_mux_flags)flags, flavor);
	for (int frame = 0; frame < num; frame++) {
		const int i = frame % STREAM_FRAMES;

		for (int track = 0; track < 2; track++) {
			if (track == bad_track)
				submit_mark(mux, &videos[track], frame, STREAM_FRAMES);
			else
				submit(mux, good, frame, i == 0, frames[i].data, frames[i].size);
		}
		sound = submit_sound(mux, sound, frame);
	}
	assert_true(mp4_mux_finalise(mux));
	mp4_mux_destroy(mux);

	int counts[2];
	const bool opened = play(&file, (const int[2]){!bad_track, 2}, counts);
	const bool right = opened && counts[0] == num && counts[1] == sound;
	if (!right)
		print_error("%s%s, %s, %s, track %d: FFmpeg %s, %d of %d pictures, %d of %d sound frames\n",
			    flavor == FLAVOR_MOV ? "mov" : "mp4", flags ? ", fragmented" : "", bad->codec, bad->name,
			    bad_track, opened ? "opens the file" : "refuses the file", counts[0], num, counts[1],
			    sound);
	bfree(file.buf);
	return right ? 0 : 1;
}

static void the_other_tracks_play(void **state)
{
	(void)state;
	const struct header_case *stream = find_frames();
	int wrong = 0;

	av_log_set_level(AV_LOG_QUIET);
	for (int mode = 0; mode < 4; mode++) {
		for (size_t i = 0; i < CASES(unusable_headers); i++) {
			wrong += check_played(stream, &unusable_headers[i], 0, mode);
			wrong += check_played(stream, &unusable_headers[i], 1, mode);
		}
	}
	assert_int_equal(wrong, 0);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(count_errors, NULL);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(usable_headers_are_in_the_file),
		cmocka_unit_test(an_unusable_header_leaves_no_wrong_box),
		cmocka_unit_test(the_other_tracks_play),
	};
	return cmocka_run_group_tests(tests, setup, NULL);
}
