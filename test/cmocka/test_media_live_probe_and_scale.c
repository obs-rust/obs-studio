/*
 * Verify the remaining media-playback latency fixes for #6564:
 *
 * 1. Unbuffered live streams (!is_local_file && buffering == 0) cap FFmpeg's
 *    probesize and analyzeduration so avformat_find_stream_info() does not
 *    stall up to 5 MB / 5 s before delivering the first frame, while honoring
 *    explicit user overrides in ffmpeg_options and leaving local files and
 *    buffered streams at FFmpeg defaults.
 * 2. Software pixel-format conversion (sws_scale) runs during
 *    mp_media_prepare_frames() before the presentation sleep instead of after
 *    waking in mp_media_next_video(), and does not run twice across preload
 *    plus presentation or redundant prepare calls while a video frame waits.
 * 3. An early wake signal in mp_media_sleep() (for example the wake event
 *    signaled by mp_media_play() or a control request when delta_ms <= 200)
 *    returns true so the media thread handles control requests without
 *    delivering the next frame before its presentation deadline.
 */

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <cmocka.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libswscale/swscale.h>

#include <util/c99defs.h>
#include <util/platform.h>
#include <util/threading.h>

#include <media-playback/media-playback.h>

static size_t sws_scale_calls;
static int (*const real_sws_scale)(struct SwsContext *, const uint8_t *const[], const int[], int, int, uint8_t *const[],
				   const int[]) = sws_scale;

static int tracked_sws_scale(struct SwsContext *c, const uint8_t *const srcSlice[], const int srcStride[],
			     int srcSliceY, int srcSliceH, uint8_t *const dst[], const int dstStride[])
{
	sws_scale_calls++;
	return real_sws_scale(c, srcSlice, srcStride, srcSliceY, srcSliceH, dst, dstStride);
}

struct mp_media;
extern void mp_media_free_packet(struct mp_media *media, AVPacket *pkt);
#define sws_scale tracked_sws_scale
#include "media.c"
#undef sws_scale

#define TEST_W 64
#define TEST_H 48
#define TEST_FPS 30
#define EXPECTED_MAX_LIVE_PROBESIZE (512 * 1024)
#define EXPECTED_MAX_LIVE_ANALYZE_US 500000

static char clip_path[512];

static bool encode_rgb24_frame(AVFormatContext *oc, AVStream *st, AVCodecContext *enc, AVFrame *f, AVPacket *pkt,
			       int64_t pts, uint8_t r, uint8_t g, uint8_t b)
{
	if (av_frame_make_writable(f) < 0)
		return false;

	for (int y = 0; y < TEST_H; y++) {
		uint8_t *row = f->data[0] + (size_t)y * (size_t)f->linesize[0];
		for (int x = 0; x < TEST_W; x++) {
			row[x * 3 + 0] = r;
			row[x * 3 + 1] = g;
			row[x * 3 + 2] = b;
		}
	}

	f->pts = pts;
	if (avcodec_send_frame(enc, f) < 0)
		return false;

	int ret;
	while ((ret = avcodec_receive_packet(enc, pkt)) == 0) {
		pkt->stream_index = st->index;
		pkt->duration = 1;
		av_packet_rescale_ts(pkt, enc->time_base, st->time_base);
		if (av_interleaved_write_frame(oc, pkt) < 0)
			return false;
	}
	return ret == AVERROR(EAGAIN) || ret == AVERROR_EOF;
}

/* Matroska clip with two RGB24 PNG frames (frame 0 red, frame 1 blue).
 * RGB24 requires sws_scale conversion to BGRA in media-playback. */
static bool write_rgb24_clip(const char *path)
{
	AVFormatContext *oc = NULL;
	AVCodecContext *enc = NULL;
	AVStream *st = NULL;
	AVFrame *f = av_frame_alloc();
	AVPacket *pkt = av_packet_alloc();
	bool ok = false;

	if (!f || !pkt || avformat_alloc_output_context2(&oc, NULL, "matroska", path) < 0)
		goto done;

	const AVCodec *codec = avcodec_find_encoder(AV_CODEC_ID_PNG);
	if (!codec || !(enc = avcodec_alloc_context3(codec)))
		goto done;

	enc->width = TEST_W;
	enc->height = TEST_H;
	enc->pix_fmt = AV_PIX_FMT_RGB24;
	enc->time_base = (AVRational){1, TEST_FPS};
	if (avcodec_open2(enc, codec, NULL) < 0)
		goto done;

	st = avformat_new_stream(oc, NULL);
	if (!st || avcodec_parameters_from_context(st->codecpar, enc) < 0)
		goto done;
	st->time_base = (AVRational){1, 1000};
	st->avg_frame_rate = (AVRational){TEST_FPS, 1};

	if (avio_open(&oc->pb, path, AVIO_FLAG_WRITE) < 0)
		goto done;
	if (avformat_write_header(oc, NULL) < 0)
		goto done_io;

	f->width = TEST_W;
	f->height = TEST_H;
	f->format = AV_PIX_FMT_RGB24;
	if (av_frame_get_buffer(f, 0) < 0)
		goto done_io;

	if (!encode_rgb24_frame(oc, st, enc, f, pkt, 0, 255, 0, 0))
		goto done_io;
	if (!encode_rgb24_frame(oc, st, enc, f, pkt, 1, 0, 0, 255))
		goto done_io;

	if (avcodec_send_frame(enc, NULL) < 0)
		goto done_io;
	int ret;
	while ((ret = avcodec_receive_packet(enc, pkt)) == 0) {
		pkt->stream_index = st->index;
		pkt->duration = 1;
		av_packet_rescale_ts(pkt, enc->time_base, st->time_base);
		if (av_interleaved_write_frame(oc, pkt) < 0)
			goto done_io;
	}
	if (ret != AVERROR(EAGAIN) && ret != AVERROR_EOF)
		goto done_io;

	ok = av_write_trailer(oc) >= 0;

done_io:
	avio_closep(&oc->pb);
done:
	av_packet_free(&pkt);
	av_frame_free(&f);
	avcodec_free_context(&enc);
	avformat_free_context(oc);
	return ok;
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	const char *tmp = getenv("TMPDIR");
	if (!tmp || !*tmp)
		tmp = getenv("TEMP");
	if (!tmp || !*tmp)
		tmp = "/tmp";
	snprintf(clip_path, sizeof(clip_path), "%s/obs-live-probe-scale-%llu.mkv", tmp,
		 (unsigned long long)os_gettime_ns());
	if (!write_rgb24_clip(clip_path)) {
		fprintf(stderr, "could not write RGB24 test clip\n");
		return -1;
	}
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	os_unlink(clip_path);
	return 0;
}

struct frame_capture {
	size_t count;
	uint32_t width;
	uint32_t height;
	enum video_format format;
	uint8_t px[4];
};

static void capture_frame(void *opaque, struct obs_source_frame *frame)
{
	struct frame_capture *cap = opaque;
	cap->count++;
	cap->width = frame->width;
	cap->height = frame->height;
	cap->format = frame->format;
	if (frame->data[0] && frame->width > 0 && frame->height > 0) {
		const uint8_t *row = frame->data[0] + (size_t)(frame->height / 2) * frame->linesize[0];
		const uint8_t *px = row + (size_t)(frame->width / 2) * 4;
		memcpy(cap->px, px, 4);
	}
}

static void unbuffered_live_caps_probe_and_analyze_duration(void **state)
{
	UNUSED_PARAMETER(state);
	mp_media_t m;
	struct mp_media_info info = {
		.path = clip_path,
		.buffering = 0,
		.speed = 100,
		.force_range = VIDEO_RANGE_DEFAULT,
		.is_local_file = false,
		.full_decode = true,
	};

	assert_true(mp_media_init(&m, &info));
	assert_true(mp_media_init2(&m));
	assert_non_null(m.fmt);
	assert_true((m.fmt->flags & AVFMT_FLAG_NOBUFFER) != 0);

	if (m.fmt->probesize <= 0 || m.fmt->probesize > EXPECTED_MAX_LIVE_PROBESIZE ||
	    m.fmt->max_analyze_duration <= 0 || m.fmt->max_analyze_duration > EXPECTED_MAX_LIVE_ANALYZE_US) {
		fprintf(stderr,
			"expected capped live probe limits (<=%d bytes, <=%d us), got probesize=%lld analyzeduration=%lld\n",
			EXPECTED_MAX_LIVE_PROBESIZE, EXPECTED_MAX_LIVE_ANALYZE_US, (long long)m.fmt->probesize,
			(long long)m.fmt->max_analyze_duration);
		mp_media_free(&m);
		fail();
	}

	assert_true(m.has_video);
	assert_non_null(m.v.decoder);
	assert_int_equal(m.v.decoder->thread_type, FF_THREAD_SLICE);
	assert_true((m.v.decoder->flags & AV_CODEC_FLAG_LOW_DELAY) != 0);

	mp_media_free(&m);
}

static void unbuffered_live_respects_user_probe_options(void **state)
{
	UNUSED_PARAMETER(state);
	mp_media_t m;
	char opts[] = "probesize=1048576 analyzeduration=1500000";
	struct mp_media_info info = {
		.path = clip_path,
		.ffmpeg_options = opts,
		.buffering = 0,
		.speed = 100,
		.force_range = VIDEO_RANGE_DEFAULT,
		.is_local_file = false,
		.full_decode = true,
	};

	assert_true(mp_media_init(&m, &info));
	assert_true(mp_media_init2(&m));
	assert_non_null(m.fmt);
	assert_int_equal(m.fmt->probesize, 1048576);
	assert_int_equal(m.fmt->max_analyze_duration, 1500000);

	mp_media_free(&m);
}

static void local_and_buffered_keep_default_probe_limits(void **state)
{
	UNUSED_PARAMETER(state);

	AVFormatContext *defaults = avformat_alloc_context();
	assert_non_null(defaults);
	const int64_t default_probesize = defaults->probesize;
	const int64_t default_analyze = defaults->max_analyze_duration;
	avformat_free_context(defaults);

	/* Local file with buffering == 0 keeps FFmpeg defaults. */
	{
		mp_media_t m;
		struct mp_media_info info = {
			.path = clip_path,
			.buffering = 0,
			.speed = 100,
			.force_range = VIDEO_RANGE_DEFAULT,
			.is_local_file = true,
			.full_decode = true,
		};
		assert_true(mp_media_init(&m, &info));
		assert_true(mp_media_init2(&m));
		assert_int_equal(m.fmt->probesize, default_probesize);
		assert_int_equal(m.fmt->max_analyze_duration, default_analyze);
		mp_media_free(&m);
	}

	/* Buffered network stream keeps FFmpeg defaults. */
	{
		mp_media_t m;
		struct mp_media_info info = {
			.path = clip_path,
			.buffering = 2 * 1024 * 1024,
			.speed = 100,
			.force_range = VIDEO_RANGE_DEFAULT,
			.is_local_file = false,
			.full_decode = true,
		};
		assert_true(mp_media_init(&m, &info));
		assert_true(mp_media_init2(&m));
		assert_int_equal(m.fmt->probesize, default_probesize);
		assert_int_equal(m.fmt->max_analyze_duration, default_analyze);
		mp_media_free(&m);
	}
}

static void prepare_frames_runs_sws_scale_before_next_video(void **state)
{
	UNUSED_PARAMETER(state);
	struct frame_capture cap = {0};
	mp_media_t m;
	struct mp_media_info info = {
		.opaque = &cap,
		.v_cb = capture_frame,
		.v_preload_cb = capture_frame,
		.path = clip_path,
		.buffering = 2 * 1024 * 1024,
		.speed = 100,
		.force_range = VIDEO_RANGE_DEFAULT,
		.is_local_file = true,
		.full_decode = true,
	};

	sws_scale_calls = 0;
	assert_true(mp_media_init(&m, &info));
	m.full_decode = true;
	assert_true(mp_media_init2(&m));
	assert_true(m.has_video);

	/* Frame 0: sws_scale must run during mp_media_prepare_frames(), before sleep. */
	assert_true(mp_media_prepare_frames(&m));
	assert_non_null(m.swscale);
	if (sws_scale_calls != 1) {
		fprintf(stderr, "expected 1 sws_scale call in prepare_frames(frame 0), got %zu\n", sws_scale_calls);
		mp_media_free(&m);
		fail();
	}

	/* Preload delivery of frame 0 must reuse the prepared scaled output (0 extra sws_scale calls). */
	mp_media_next_video(&m, true);
	if (sws_scale_calls != 1) {
		fprintf(stderr, "expected 0 extra sws_scale calls in preload next_video, got total %zu\n",
			sws_scale_calls);
		mp_media_free(&m);
		fail();
	}
	assert_int_equal(cap.count, 1);
	assert_int_equal(cap.width, TEST_W);
	assert_int_equal(cap.height, TEST_H);
	assert_int_equal(cap.format, VIDEO_FORMAT_BGRA);
	/* Frame 0 is red -> BGRA (B=0, G=0, R=255). */
	assert_int_equal(cap.px[0], 0);
	assert_int_equal(cap.px[1], 0);
	assert_int_equal(cap.px[2], 255);

	/* Presentation delivery of frame 0 must also incur 0 sws_scale calls. */
	mp_media_next_video(&m, false);
	if (sws_scale_calls != 1) {
		fprintf(stderr, "expected 0 extra sws_scale calls in presentation next_video(frame 0), got total %zu\n",
			sws_scale_calls);
		mp_media_free(&m);
		fail();
	}
	assert_int_equal(cap.count, 2);
	assert_int_equal(cap.px[0], 0);
	assert_int_equal(cap.px[1], 0);
	assert_int_equal(cap.px[2], 255);

	/* Frame 1: prepare scales it once; calling prepare again while video waits must not rescale. */
	assert_true(mp_media_prepare_frames(&m));
	assert_int_equal(sws_scale_calls, 2);
	assert_true(mp_media_prepare_frames(&m));
	assert_int_equal(sws_scale_calls, 2);

	/* Presentation delivery of frame 1 must incur 0 sws_scale calls and deliver blue (B=255, G=0, R=0). */
	mp_media_next_video(&m, false);
	assert_int_equal(sws_scale_calls, 2);
	assert_int_equal(cap.count, 3);
	assert_int_equal(cap.px[0], 255);
	assert_int_equal(cap.px[1], 0);
	assert_int_equal(cap.px[2], 0);

	mp_media_free(&m);
}

static void early_wake_does_not_deliver_frame_before_deadline(void **state)
{
	UNUSED_PARAMETER(state);
	mp_media_t m = {0};

	assert_int_equal(os_sem_init(&m.sem, 0), 0);
	assert_int_equal(os_event_init(&m.wake, OS_EVENT_TYPE_AUTO), 0);

	/* Next frame is 100 ms in the future (< 200 ms timeout_ms), and a wake signal
	 * is already pending (for example from mp_media_play() or a control request). */
	m.next_ns = os_gettime_ns() + 100000000ULL;
	mp_media_wake(&m);

	const uint64_t start = os_gettime_ns();
	const bool not_due = mp_media_sleep(&m);
	const uint64_t elapsed_ms = (os_gettime_ns() - start) / 1000000ULL;

	os_event_destroy(m.wake);
	os_sem_destroy(m.sem);

	if (!not_due) {
		fprintf(stderr,
			"mp_media_sleep returned false after early wake (%llu ms elapsed for 100 ms deadline), which delivers the next frame early\n",
			(unsigned long long)elapsed_ms);
		fail();
	}
	assert_true(elapsed_ms < 50);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(unbuffered_live_caps_probe_and_analyze_duration),
		cmocka_unit_test(unbuffered_live_respects_user_probe_options),
		cmocka_unit_test(local_and_buffered_keep_default_probe_limits),
		cmocka_unit_test(prepare_frames_runs_sws_scale_before_next_video),
		cmocka_unit_test(early_wake_does_not_deliver_frame_before_deadline),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
