/*
 * A cached local file (full_decode) may have a stream that decodes to no
 * frames at all: its decoder opens, so the cache plays it (has_audio), but
 * there is nothing in audio_segments. The cache must play the other stream
 * to its end, report the stop, and take a seek, without reading the first
 * or second entry of the empty array.
 *
 * Fixture data/media_cached_empty_stream.mkv (1 s: 16x16 ffv1 at 10 fps,
 * plus a pcm_s16le audio stream with no packets) was generated with:
 *
 *   ffmpeg -f lavfi -i "color=c=gray:s=16x16:r=10:d=1" \
 *          -f lavfi -i "anullsrc=r=48000:cl=mono:d=1" \
 *          -c:v ffv1 -c:a pcm_s16le -t 1 base.mkv
 *   ffmpeg -i base.mkv -map 0 -c copy -bsf:a "noise=drop=1" \
 *          media_cached_empty_stream.mkv
 *
 * Every request is issued from the cache thread's own video callback, so
 * no sleeps are needed for ordering. Playback runs in real time (1 s).
 */

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

#include <cmocka.h>

#include <util/c99defs.h>
#include <media-playback/media-playback.h>
#include <media-playback/cache.h>

/* Liveness bound only; no result depends on elapsed time. */
#define WAIT_SECONDS 10
/* Video frames in the fixture. */
#define FIXTURE_FRAMES 10
/* The video frame whose callback seeks, and where to. */
#define SEEK_TRIGGER_FRAME 2
#define SEEK_MS 500

struct watch {
	mp_cache_t *cache;
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	bool seek_on_trigger;
	unsigned video_callbacks;
	unsigned audio_callbacks;
	unsigned stop_callbacks;
};

/* libobs is not started: the cache asks for the output frame interval when it
 * holds the last frame at the end (linked with --wrap). 30 fps. */
uint64_t __wrap_obs_get_frame_interval_ns(void);
uint64_t __wrap_obs_get_frame_interval_ns(void)
{
	return 33333333;
}

static const char *fixture_path;
static mp_cache_t cache;
static struct watch watch;
static bool cache_ready;
static bool watch_ready;

static void video_callback(void *opaque, struct obs_source_frame *frame)
{
	struct watch *state = opaque;
	UNUSED_PARAMETER(frame);

	pthread_mutex_lock(&state->mutex);
	unsigned callback = state->video_callbacks++;
	pthread_cond_broadcast(&state->cond);
	pthread_mutex_unlock(&state->mutex);

	if (state->seek_on_trigger && callback == SEEK_TRIGGER_FRAME)
		mp_cache_seek(state->cache, SEEK_MS);
}

static void audio_callback(void *opaque, struct obs_source_audio *audio)
{
	struct watch *state = opaque;
	UNUSED_PARAMETER(audio);

	pthread_mutex_lock(&state->mutex);
	state->audio_callbacks++;
	pthread_mutex_unlock(&state->mutex);
}

static void stop_callback(void *opaque)
{
	struct watch *state = opaque;

	pthread_mutex_lock(&state->mutex);
	state->stop_callbacks++;
	pthread_cond_broadcast(&state->cond);
	pthread_mutex_unlock(&state->mutex);
}

static int start_cache(bool seek_on_trigger)
{
	memset(&cache, 0, sizeof(cache));
	memset(&watch, 0, sizeof(watch));
	watch.cache = &cache;
	watch.seek_on_trigger = seek_on_trigger;
	if (pthread_mutex_init(&watch.mutex, NULL) != 0)
		return -1;
	if (pthread_cond_init(&watch.cond, NULL) != 0) {
		pthread_mutex_destroy(&watch.mutex);
		return -1;
	}
	watch_ready = true;

	struct mp_media_info info = {
		.opaque = &watch,
		.v_cb = video_callback,
		.a_cb = audio_callback,
		.stop_cb = stop_callback,
		.path = fixture_path,
		.speed = 100,
		.is_local_file = true,
		.full_decode = true,
	};
	cache_ready = mp_cache_init(&cache, &info);
	return cache_ready ? 0 : -1;
}

static int play_setup(void **state)
{
	UNUSED_PARAMETER(state);
	return start_cache(false);
}

static int seek_setup(void **state)
{
	UNUSED_PARAMETER(state);
	return start_cache(true);
}

static int test_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (cache_ready) {
		mp_cache_free(&cache);
		cache_ready = false;
	}
	if (watch_ready) {
		pthread_cond_destroy(&watch.cond);
		pthread_mutex_destroy(&watch.mutex);
		watch_ready = false;
	}
	return 0;
}

/* Plays the fixture once and waits for the stop it reports at its end. */
static void play_to_end(unsigned *video_callbacks, unsigned *audio_callbacks)
{
	mp_cache_play(&cache, false);

	struct timespec deadline;
	assert_int_equal(timespec_get(&deadline, TIME_UTC), TIME_UTC);
	deadline.tv_sec += WAIT_SECONDS;

	pthread_mutex_lock(&watch.mutex);
	int wait_result = 0;
	while (!watch.stop_callbacks && wait_result == 0)
		wait_result = pthread_cond_timedwait(&watch.cond, &watch.mutex, &deadline);
	*video_callbacks = watch.video_callbacks;
	*audio_callbacks = watch.audio_callbacks;
	unsigned stop_callbacks = watch.stop_callbacks;
	pthread_mutex_unlock(&watch.mutex);

	if (wait_result != 0)
		fprintf(stderr, "empty stream: video=%u audio=%u stop=%u wait=%d\n", *video_callbacks, *audio_callbacks,
			stop_callbacks, wait_result);
	assert_int_equal(wait_result, 0);
	assert_int_equal(stop_callbacks, 1);
}

static void plays_the_other_stream_to_its_end(void **state)
{
	UNUSED_PARAMETER(state);
	/* The fixture's audio stream opened, so the cache has audio with no
	 * segments: the case under test. */
	assert_true(cache.has_audio);

	unsigned video, audio;
	play_to_end(&video, &audio);

	assert_int_equal(cache.audio_segments.num, 0);
	assert_int_equal(cache.video_frames.num, FIXTURE_FRAMES);
	assert_int_equal(video, FIXTURE_FRAMES);
	assert_int_equal(audio, 0);
}

static void a_seek_lands_on_the_other_stream(void **state)
{
	UNUSED_PARAMETER(state);
	assert_true(cache.has_audio);

	unsigned video, audio;
	play_to_end(&video, &audio);

	/* Frames 0 to 2, then from the frame at 500 ms to the last one. */
	assert_int_equal(video, SEEK_TRIGGER_FRAME + 1 + FIXTURE_FRAMES - SEEK_MS / 100);
	assert_int_equal(audio, 0);
}

int main(int argc, char **argv)
{
	if (argc != 2)
		return 2;
	fixture_path = argv[1];
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(plays_the_other_stream_to_its_end, play_setup, test_teardown),
		cmocka_unit_test_setup_teardown(a_seek_lands_on_the_other_stream, seek_setup, test_teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
