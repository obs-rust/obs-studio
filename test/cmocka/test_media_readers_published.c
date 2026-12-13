#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>

#include <util/bmem.h>
#include <util/c99defs.h>
#include <util/platform.h>
#include <util/threading.h>

#include <media-playback/media-playback.h>
#include <media-playback/media.h>

/* #6702: mp_media_get_frames() and mp_media_get_duration() run on the
 * caller's thread (the Media Source's duration callback, obs-websocket's
 * GetMediaInputStatus, a Stinger's transition start), while the media thread
 * reads packets with av_read_frame() without m->mutex. Demuxers with
 * AVFMTCTX_NOHEADER (MPEG-TS, FLV) add streams there, which reallocates
 * fmt->streams, and others update a stream's nb_frames or the duration. A
 * reader that walks m->fmt, even under the mutex, races those writes.
 *
 * The readers must answer from what the media thread published under the
 * mutex when it opened the file, and never read the live context. The test
 * plays the media thread: it opens a small clip with mp_media_init2(), then
 * changes the context the way such a demuxer does during av_read_frame(),
 * without the mutex. The readers must still give the values from the open. */

#define W 8
#define H 8
#define FRAMES 4
#define FPS 10

/* The media thread's entry, shared with cache.c.h (no header). */
extern bool mp_media_init2(mp_media_t *m);

static char clip_path[512];

/* FRAMES raw BGRA frames at FPS in NUT, written with libavformat so no
 * encoder is needed. */
static bool write_clip(const char *path)
{
	AVFormatContext *oc = NULL;
	if (avformat_alloc_output_context2(&oc, NULL, "nut", path) < 0)
		return false;

	AVStream *vs = avformat_new_stream(oc, NULL);
	if (!vs)
		goto fail;

	vs->time_base = (AVRational){1, FPS};
	vs->avg_frame_rate = (AVRational){FPS, 1};
	vs->codecpar->codec_type = AVMEDIA_TYPE_VIDEO;
	vs->codecpar->codec_id = AV_CODEC_ID_RAWVIDEO;
	vs->codecpar->format = AV_PIX_FMT_BGRA;
	/* NUT stores the raw pixel format as a tag */
	vs->codecpar->codec_tag = avcodec_pix_fmt_to_codec_tag(AV_PIX_FMT_BGRA);
	vs->codecpar->width = W;
	vs->codecpar->height = H;

	if (avio_open(&oc->pb, path, AVIO_FLAG_WRITE) < 0)
		goto fail;
	if (avformat_write_header(oc, NULL) < 0)
		goto fail_io;

	static uint8_t pixels[W * H * 4];
	for (int i = 0; i < FRAMES; i++) {
		memset(pixels, 0x20 * (i + 1), sizeof(pixels));

		AVPacket *pkt = av_packet_alloc();
		if (!pkt || av_new_packet(pkt, (int)sizeof(pixels)) < 0) {
			av_packet_free(&pkt);
			goto fail_io;
		}
		memcpy(pkt->data, pixels, sizeof(pixels));
		pkt->stream_index = vs->index;
		pkt->pts = pkt->dts = av_rescale_q(i, (AVRational){1, FPS}, vs->time_base);
		pkt->duration = av_rescale_q(1, (AVRational){1, FPS}, vs->time_base);
		pkt->flags |= AV_PKT_FLAG_KEY;
		bool written = av_interleaved_write_frame(oc, pkt) >= 0;
		av_packet_free(&pkt);
		if (!written)
			goto fail_io;
	}

	av_write_trailer(oc);
	avio_closep(&oc->pb);
	avformat_free_context(oc);
	return true;

fail_io:
	avio_closep(&oc->pb);
fail:
	avformat_free_context(oc);
	return false;
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	const char *tmp = getenv("TMPDIR");
	if (!tmp || !*tmp)
		tmp = "/tmp";
	snprintf(clip_path, sizeof(clip_path), "%s/obs-media-readers-%llu.nut", tmp,
		 (unsigned long long)os_gettime_ns());
	return write_clip(clip_path) ? 0 : -1;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (*clip_path)
		os_unlink(clip_path);
	return 0;
}

/* What mp_media_free() would release of an mp_media_init2() that ran on
 * this thread, without a media thread to kill. */
static void close_media(mp_media_t *media)
{
	if (media->has_video)
		mp_decode_free(&media->v);
	if (media->has_audio)
		mp_decode_free(&media->a);
	avformat_close_input(&media->fmt);
	pthread_mutex_destroy(&media->mutex);
	bfree(media->path);
}

static void readers_answer_from_the_open_not_the_live_context(void **state)
{
	UNUSED_PARAMETER(state);

	mp_media_t media = {0};
	assert_int_equal(pthread_mutex_init(&media.mutex, NULL), 0);
	media.path = bstrdup(clip_path);
	media.is_local_file = true;

	assert_true(mp_media_init2(&media));
	assert_true(media.has_video);

	int64_t frames = mp_media_get_frames(&media);
	int64_t duration = mp_media_get_duration(&media);
	fprintf(stderr, "after the open: %lld frames, %lld us\n", (long long)frames, (long long)duration);
	assert_true(frames > 0);
	assert_true(duration > 0);

	/* What av_read_frame() on the media thread does to the context with
	 * such a demuxer, without m->mutex: a stream turns up (reallocating
	 * fmt->streams), the video stream's count and the duration change. */
	AVFormatContext *fmt = media.fmt;
	AVStream *late = avformat_new_stream(fmt, NULL);
	assert_non_null(late);
	late->codecpar->codec_type = AVMEDIA_TYPE_AUDIO;
	int v = av_find_best_stream(fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
	assert_true(v >= 0);
	fmt->streams[v]->nb_frames = 1000 * FRAMES;
	fmt->duration = 1000 * duration;

	int64_t frames_after = mp_media_get_frames(&media);
	int64_t duration_after = mp_media_get_duration(&media);
	fprintf(stderr, "with the context changed: %lld frames, %lld us\n", (long long)frames_after,
		(long long)duration_after);

	close_media(&media);

	assert_int_equal(frames_after, frames);
	assert_int_equal(duration_after, duration);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(readers_answer_from_the_open_not_the_live_context),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
