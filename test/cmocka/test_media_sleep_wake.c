/*
 * A stop or a seek must wake the media-playback thread while it waits for
 * the next frame, not after the rest of its 200 ms sleep slice (#6564).
 *
 * Between two frames the media and cache threads slept in 200 ms slices
 * with os_sleep_ms(), so a stop, a seek or a stinger transition stalled for
 * up to 200 ms before the thread saw it. The cases write a 1 fps video
 * (MPEG-4 part 2, built into FFmpeg), play it, wait for its first frame,
 * then ask for a stop or a seek (media and cache paths) while the thread
 * waits for the second frame, and check that the thread handles it well
 * under the sleep slice.
 */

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

#include <obs.h>
#include <util/platform.h>
#include <util/threading.h>

#include <media-playback/media-playback.h>

#define W 64
#define H 64
#define FRAMES 4
/* the request comes this long after the first frame, inside the first
 * 200 ms sleep slice */
#define REQUEST_DELAY_MS 30
/* well under the 200 ms slice; generous for loaded CI hosts */
#define MAX_WAKE_MS 80

static char clip_path[512];

static bool write_packets(AVFormatContext *oc, AVCodecContext *enc, AVStream *st, AVPacket *pkt)
{
	int ret;
	while ((ret = avcodec_receive_packet(enc, pkt)) >= 0) {
		pkt->stream_index = st->index;
		av_packet_rescale_ts(pkt, enc->time_base, st->time_base);
		if (av_interleaved_write_frame(oc, pkt) < 0)
			return false;
	}
	return ret == AVERROR(EAGAIN) || ret == AVERROR_EOF;
}

/* Matroska, FRAMES video frames one second apart. */
static bool write_clip(const char *path)
{
	AVFormatContext *oc = NULL;
	AVCodecContext *enc = NULL;
	AVStream *st = NULL;
	AVPacket *pkt = av_packet_alloc();
	AVFrame *f = av_frame_alloc();
	bool ok = false;

	if (!pkt || !f || avformat_alloc_output_context2(&oc, NULL, "matroska", path) < 0)
		goto done;
	const AVCodec *codec = avcodec_find_encoder(AV_CODEC_ID_MPEG4);
	if (!codec || !(enc = avcodec_alloc_context3(codec)))
		goto done;
	enc->width = W;
	enc->height = H;
	enc->pix_fmt = AV_PIX_FMT_YUV420P;
	enc->time_base = (AVRational){1, 1};
	enc->framerate = (AVRational){1, 1};
	enc->gop_size = 1;
	enc->max_b_frames = 0;
	if (oc->oformat->flags & AVFMT_GLOBALHEADER)
		enc->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
	if (avcodec_open2(enc, codec, NULL) < 0)
		goto done;
	if (!(st = avformat_new_stream(oc, NULL)) || avcodec_parameters_from_context(st->codecpar, enc) < 0)
		goto done;
	st->time_base = enc->time_base;

	if (avio_open(&oc->pb, path, AVIO_FLAG_WRITE) < 0)
		goto done;
	if (avformat_write_header(oc, NULL) < 0)
		goto done_io;

	f->width = W;
	f->height = H;
	f->format = AV_PIX_FMT_YUV420P;
	if (av_frame_get_buffer(f, 0) < 0)
		goto done_io;

	for (int n = 0; n < FRAMES; n++) {
		if (av_frame_make_writable(f) < 0)
			goto done_io;
		for (int y = 0; y < H; y++)
			memset(f->data[0] + y * f->linesize[0], 16 + n * 40, W);
		for (int y = 0; y < H / 2; y++) {
			memset(f->data[1] + y * f->linesize[1], 128, W / 2);
			memset(f->data[2] + y * f->linesize[2], 128, W / 2);
		}
		f->pts = n;
		if (avcodec_send_frame(enc, f) < 0 || !write_packets(oc, enc, st, pkt))
			goto done_io;
	}
	if (avcodec_send_frame(enc, NULL) < 0 || !write_packets(oc, enc, st, pkt))
		goto done_io;
	ok = av_write_trailer(oc) >= 0;

done_io:
	avio_closep(&oc->pb);
done:
	avcodec_free_context(&enc);
	av_frame_free(&f);
	av_packet_free(&pkt);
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
	snprintf(clip_path, sizeof(clip_path), "%s/obs-sleep-wake-%llu.mkv", tmp, (unsigned long long)os_gettime_ns());
	if (!write_clip(clip_path)) {
		fprintf(stderr, "could not write the test clip\n");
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

struct player {
	media_playback_t *mp;
	os_event_t *first_frame;
	os_event_t *handled;
	volatile long frames;
	volatile long seeking;
};

static void video_cb(void *opaque, struct obs_source_frame *f)
{
	UNUSED_PARAMETER(f);
	struct player *p = opaque;
	if (os_atomic_inc_long(&p->frames) == 1)
		os_event_signal(p->first_frame);
	else if (os_atomic_load_long(&p->seeking))
		os_event_signal(p->handled);
}

static void seek_cb(void *opaque, struct obs_source_frame *f)
{
	UNUSED_PARAMETER(f);
	struct player *p = opaque;
	if (os_atomic_load_long(&p->seeking))
		os_event_signal(p->handled);
}

static void preload_cb(void *opaque, struct obs_source_frame *f)
{
	UNUSED_PARAMETER(opaque);
	UNUSED_PARAMETER(f);
}

static void stop_cb(void *opaque)
{
	struct player *p = opaque;
	os_event_signal(p->handled);
}

enum request { REQUEST_STOP, REQUEST_SEEK };

/* Milliseconds from the request to the thread handling it. */
static int64_t wake_ms(bool full_decode, enum request request)
{
	struct player p = {0};
	assert_int_equal(os_event_init(&p.first_frame, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&p.handled, OS_EVENT_TYPE_MANUAL), 0);

	struct mp_media_info info = {
		.opaque = &p,
		.v_cb = video_cb,
		.v_preload_cb = preload_cb,
		.v_seek_cb = seek_cb,
		.stop_cb = stop_cb,
		.path = clip_path,
		.speed = 100,
		.force_range = VIDEO_RANGE_DEFAULT,
		.is_local_file = true,
		.full_decode = full_decode,
	};
	p.mp = media_playback_create(&info);
	assert_non_null(p.mp);
	media_playback_play(p.mp, false, false);

	/* the cache decodes the whole file first */
	assert_int_equal(os_event_timedwait(p.first_frame, 10000), 0);
	os_sleep_ms(REQUEST_DELAY_MS);

	const uint64_t start = os_gettime_ns();
	if (request == REQUEST_SEEK) {
		os_atomic_set_long(&p.seeking, 1);
		media_playback_seek(p.mp, 0);
	} else {
		media_playback_stop(p.mp);
	}
	const int ret = os_event_timedwait(p.handled, 2000);
	const int64_t ms = (int64_t)((os_gettime_ns() - start) / 1000000);

	media_playback_destroy(p.mp);
	os_event_destroy(p.first_frame);
	os_event_destroy(p.handled);

	assert_int_equal(ret, 0);
	fprintf(stderr, "  handled after %lld ms\n", (long long)ms);
	return ms;
}

static void media_stop_wakes(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(wake_ms(false, REQUEST_STOP) < MAX_WAKE_MS);
}

static void media_seek_wakes(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(wake_ms(false, REQUEST_SEEK) < MAX_WAKE_MS);
}

static void cache_stop_wakes(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(wake_ms(true, REQUEST_STOP) < MAX_WAKE_MS);
}

static void cache_seek_wakes(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(wake_ms(true, REQUEST_SEEK) < MAX_WAKE_MS);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(media_stop_wakes),
		cmocka_unit_test(media_seek_wakes),
		cmocka_unit_test(cache_stop_wakes),
		cmocka_unit_test(cache_seek_wakes),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
