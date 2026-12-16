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

/* #7000: Stop and then Play on the same tick. mp_media_stop() (and
 * mp_cache_stop()) only flag the stop; the media thread handles it in
 * mp_media_reset() (mp_cache_reset()). The reset reads the stop flag under
 * the mutex, releases the mutex, prepares the first frame, hands it to the
 * preload callback and only then calls stop_cb. A Play that arrives in that
 * window starts playback again, but the reset still reports the stop. The
 * Media Source then sets OBS_MEDIA_STATE_ENDED on a source that plays
 * (test_media_play_after_stop, play_right_after_stop, failed on CI).
 *
 * The window is short, so the test opens it on purpose: the preload callback
 * runs inside it, and calls media_playback_play() once after the stop, like a
 * Play from another thread at that moment. After the first frame of the new
 * playback, the reset is over: a stop reported after the Play is the bug. */

#define W 8
#define H 8
#define FRAMES 20
#define FPS 10
#define WAIT_MS 10000

static char clip_path[512];

struct late_stop {
	media_playback_t *mp;
	os_event_t *first_frame;
	os_event_t *frame_after_play;
	volatile bool armed;
	volatile bool played;
	volatile long stops_after_play;
	volatile long stops;
};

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
		memset(pixels, 0x10 * (i % 8 + 1), sizeof(pixels));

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
	snprintf(clip_path, sizeof(clip_path), "%s/obs-media-late-stop-%llu.nut", tmp,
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

static void on_video(void *opaque, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(frame);
	struct late_stop *ls = opaque;
	os_event_signal(ls->first_frame);
	if (ls->played)
		os_event_signal(ls->frame_after_play);
}

/* Runs on the media thread inside the reset of the stop: between the read
 * of the stop flag and stop_cb. */
static void on_preload(void *opaque, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(frame);
	struct late_stop *ls = opaque;
	if (!ls->armed || ls->played)
		return;
	ls->played = true;
	media_playback_play(ls->mp, false, false);
}

static void on_stop(void *opaque)
{
	struct late_stop *ls = opaque;
	os_atomic_inc_long(&ls->stops);
	if (ls->played)
		os_atomic_inc_long(&ls->stops_after_play);
}

static void late_stop_is_not_reported(bool full_decode)
{
	struct late_stop ls = {0};
	assert_int_equal(os_event_init(&ls.first_frame, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&ls.frame_after_play, OS_EVENT_TYPE_MANUAL), 0);

	struct mp_media_info info = {
		.opaque = &ls,
		.v_cb = on_video,
		.v_preload_cb = on_preload,
		.stop_cb = on_stop,
		.path = clip_path,
		.is_local_file = true,
		.full_decode = full_decode,
	};
	ls.mp = media_playback_create(&info);
	assert_non_null(ls.mp);

	media_playback_play(ls.mp, false, false);
	assert_int_equal(os_event_timedwait(ls.first_frame, WAIT_MS), 0);

	ls.armed = true;
	media_playback_stop(ls.mp);

	/* The first frame after the Play comes after the reset of the stop,
	 * and so after its stop_cb, if there is one. */
	int waited = os_event_timedwait(ls.frame_after_play, WAIT_MS);

	fprintf(stderr, "%s: preload played %d, frame after play %d, stops %ld, after the play %ld\n",
		full_decode ? "cache" : "media", ls.played, waited == 0, os_atomic_load_long(&ls.stops),
		os_atomic_load_long(&ls.stops_after_play));

	assert_true(ls.played);
	assert_int_equal(waited, 0);
	assert_int_equal(os_atomic_load_long(&ls.stops_after_play), 0);

	media_playback_destroy(ls.mp);
	os_event_destroy(ls.first_frame);
	os_event_destroy(ls.frame_after_play);
}

static void media_late_stop_is_not_reported(void **state)
{
	UNUSED_PARAMETER(state);
	late_stop_is_not_reported(false);
}

static void cache_late_stop_is_not_reported(void **state)
{
	UNUSED_PARAMETER(state);
	late_stop_is_not_reported(true);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(media_late_stop_is_not_reported),
		cmocka_unit_test(cache_late_stop_is_not_reported),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
