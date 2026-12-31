/* The C side of the media_open fuzz target (#7691): opens one file through
 * the hybrid shared/media-playback, the C that the Rust port in
 * rust/obs-media-playback runs under, plays it within a budget and closes it. */

#include <media-playback/media-playback.h>
#include <util/threading.h>

#include <stdatomic.h>

/* A valid file plays in real time: stop after this many frames or this many
 * milliseconds, whichever comes first, so a long file ends. */
#define FUZZ_FRAME_BUDGET 12
#define FUZZ_TIME_BUDGET_MS 1500

struct fuzz_run {
	os_event_t *done;
	atomic_int video;
	atomic_int audio;
};

static void on_video(void *opaque, struct obs_source_frame *frame)
{
	struct fuzz_run *run = opaque;
	/* Read every plane line the frame says it has: a frame the decoder
	 * describes wrongly shows up under ASan here. */
	volatile uint8_t sink = 0;
	if (frame->data[0] && frame->linesize[0] && frame->height)
		sink ^= frame->data[0][(size_t)frame->linesize[0] * (frame->height - 1)];
	(void)sink;
	if (atomic_fetch_add(&run->video, 1) + 1 >= FUZZ_FRAME_BUDGET)
		os_event_signal(run->done);
}

static void on_audio(void *opaque, struct obs_source_audio *audio)
{
	struct fuzz_run *run = opaque;
	(void)audio;
	if (atomic_fetch_add(&run->audio, 1) + 1 >= 8 * FUZZ_FRAME_BUDGET)
		os_event_signal(run->done);
}

static void on_stop(void *opaque)
{
	struct fuzz_run *run = opaque;
	os_event_signal(run->done);
}

/* mode bit 0: full_decode (the cached path), bit 1: measure_duration,
 * bit 2: request_preload, bit 3: seek to the middle once playing,
 * bit 4: loop, bit 5: 200 % speed. */
int mp_fuzz_open(const char *path, unsigned mode)
{
	struct fuzz_run run = {0};
	if (os_event_init(&run.done, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;

	struct mp_media_info info = {
		.opaque = &run,
		.v_cb = on_video,
		.v_preload_cb = on_video,
		.v_seek_cb = on_video,
		.a_cb = on_audio,
		.stop_cb = on_stop,
		.path = path,
		.speed = (mode & 32) ? 200 : 100,
		.force_range = VIDEO_RANGE_DEFAULT,
		.is_local_file = true,
		.full_decode = (mode & 1) != 0,
		.measure_duration = (mode & 2) != 0,
		.request_preload = (mode & 4) != 0,
	};

	media_playback_t *mp = media_playback_create(&info);
	if (!mp) {
		os_event_destroy(run.done);
		return 0;
	}

	/* What a media source asks from the UI thread while the file plays. */
	int64_t duration = media_playback_get_duration(mp);
	(void)media_playback_get_frames(mp);
	(void)media_playback_has_video(mp);
	(void)media_playback_has_audio(mp);

	media_playback_play(mp, (mode & 16) != 0, false);
	if (mode & 8) {
		os_event_timedwait(run.done, FUZZ_TIME_BUDGET_MS / 4);
		media_playback_seek(mp, duration > 0 ? duration / 2 : 0);
	}
	os_event_timedwait(run.done, FUZZ_TIME_BUDGET_MS);
	(void)media_playback_get_current_time(mp);
	media_playback_stop(mp);
	media_playback_destroy(mp);
	os_event_destroy(run.done);
	return 1;
}
