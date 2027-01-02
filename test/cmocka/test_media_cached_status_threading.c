/*
 * The status of a cached local file (full_decode) is asked for on the
 * caller's thread: the source's media controls read the time and the frame
 * count while the cache thread decodes the file and then plays it (#8336).
 * mp_cache_get_frames() must not read the frame array while fill_video()
 * grows it, and mp_cache_get_current_time() must not read the next
 * timestamps while the cache thread moves them on every frame, on a seek
 * and at the end of each loop. The media side does this under m->mutex
 * (#3643).
 *
 * On a 64-bit host the unlocked reads do not tear, so the values asserted
 * here are right on both libraries; the race shows under ThreadSanitizer,
 * which this test runs under in the sanitizer lanes.
 *
 * Fixture: data/media_cached_empty_stream.mkv (1 s, 16x16 ffv1 at 10 fps,
 * plus an audio stream with no packets; see test_media_cached_empty_stream.c
 * for how it was made).
 *
 * The test thread waits on relaxed atomic counters only, so nothing but the
 * cache's own locking orders its reads after the cache thread's writes.
 *
 * Each pass around the loop plays like the first (#8337): when frame k is
 * sent the time is k frames in, and the frame's timestamp is one frame after
 * the one before, also across the loop. mp_cache_reset() used to set the next
 * timestamps to frame 1's while frame 0 played next, so every later pass ran
 * one frame ahead (1100 ms on a 1 s file) and its first frame had the
 * timestamp of the last frame before it.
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
#define WAIT_SECONDS 20
/* Video frames in the fixture, and its length in ms. */
#define FIXTURE_FRAMES 10
#define FIXTURE_MS 1000
#define FRAME_MS 100
/* Frames to play: through the end of the file and around the loop twice. */
#define PLAYED_FRAMES (2 * FIXTURE_FRAMES + 3)

/* libobs is not started: the cache asks for the output frame interval when it
 * holds the last frame at the end (linked with --wrap). 30 fps. */
uint64_t __wrap_obs_get_frame_interval_ns(void);
uint64_t __wrap_obs_get_frame_interval_ns(void)
{
	return 33333333;
}

static const char *fixture_path;
static mp_cache_t cache;
static bool cache_ready;
static unsigned video_callbacks;
/* Written by the cache thread for the first PLAYED_FRAMES frames, read by
 * the test thread after mp_cache_free() has joined it. */
static int64_t sent_time_ms[PLAYED_FRAMES];
static uint64_t sent_ts[PLAYED_FRAMES];

static void video_callback(void *opaque, struct obs_source_frame *frame)
{
	UNUSED_PARAMETER(opaque);
	unsigned n = __atomic_load_n(&video_callbacks, __ATOMIC_RELAXED);
	if (n < PLAYED_FRAMES) {
		/* The cache thread is the only writer of the time, so this
		 * reads the time this frame is sent at. */
		sent_time_ms[n] = mp_cache_get_current_time(&cache);
		sent_ts[n] = frame->timestamp;
	}
	__atomic_fetch_add(&video_callbacks, 1, __ATOMIC_RELAXED);
}

static int test_setup(void **state)
{
	UNUSED_PARAMETER(state);
	memset(&cache, 0, sizeof(cache));
	__atomic_store_n(&video_callbacks, 0, __ATOMIC_RELAXED);

	struct mp_media_info info = {
		.v_cb = video_callback,
		.path = fixture_path,
		.speed = 100,
		.is_local_file = true,
		.full_decode = true,
	};
	/* Starts the cache thread, which decodes the whole file first. */
	cache_ready = mp_cache_init(&cache, &info);
	return cache_ready ? 0 : -1;
}

static int test_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (cache_ready) {
		mp_cache_free(&cache);
		cache_ready = false;
	}
	return 0;
}

static bool before(const struct timespec *deadline)
{
	struct timespec now;
	if (timespec_get(&now, TIME_UTC) != TIME_UTC)
		return false;
	return now.tv_sec < deadline->tv_sec || (now.tv_sec == deadline->tv_sec && now.tv_nsec < deadline->tv_nsec);
}

static void pause_briefly(void)
{
	struct timespec wait = {0, 1000000};
	nanosleep(&wait, NULL);
}

static void status_while_decoding_and_looping(void **state)
{
	UNUSED_PARAMETER(state);

	struct timespec deadline;
	assert_int_equal(timespec_get(&deadline, TIME_UTC), TIME_UTC);
	deadline.tv_sec += WAIT_SECONDS;

	/* While the cache thread decodes: the count only grows, up to the
	 * whole file, and nothing has played. */
	int64_t frames = 0;
	unsigned decode_queries = 0;
	while (frames < FIXTURE_FRAMES && before(&deadline)) {
		int64_t now = mp_cache_get_frames(&cache);
		assert_true(now >= frames);
		assert_true(now <= FIXTURE_FRAMES);
		frames = now;
		assert_int_equal(mp_cache_get_current_time(&cache), 0);
		decode_queries++;
		pause_briefly();
	}
	assert_int_equal(frames, FIXTURE_FRAMES);

	/* While it plays and loops: the time stays inside the file (#8337). */
	mp_cache_play(&cache, true);
	unsigned play_queries = 0;
	while (__atomic_load_n(&video_callbacks, __ATOMIC_RELAXED) < PLAYED_FRAMES && before(&deadline)) {
		int64_t ms = mp_cache_get_current_time(&cache);
		assert_true(ms >= 0);
		assert_true(ms <= FIXTURE_MS);
		assert_int_equal(mp_cache_get_frames(&cache), FIXTURE_FRAMES);
		play_queries++;
		pause_briefly();
	}
	unsigned played = __atomic_load_n(&video_callbacks, __ATOMIC_RELAXED);
	if (played < PLAYED_FRAMES)
		fprintf(stderr, "status threading: played=%u decode_queries=%u play_queries=%u\n", played,
			decode_queries, play_queries);
	assert_true(played >= PLAYED_FRAMES);
	assert_true(play_queries > 0);

	mp_cache_stop(&cache);
	/* Joins the cache thread: the callbacks' records are complete. */
	mp_cache_free(&cache);
	cache_ready = false;

	/* Every pass sends frame k at k frames in, and each frame one frame
	 * after the one before it, also from the last frame of a pass to the
	 * first of the next. */
	unsigned wrong = 0;
	for (unsigned i = 0; i < PLAYED_FRAMES; i++) {
		int64_t want = (int64_t)(i % FIXTURE_FRAMES) * FRAME_MS;
		if (sent_time_ms[i] != want) {
			fprintf(stderr, "status threading: frame %u (pass %u) sent at %lld ms, want %lld\n", i,
				i / FIXTURE_FRAMES + 1, (long long)sent_time_ms[i], (long long)want);
			wrong++;
		}
		/* The first play has no system-time anchor yet (play_sys_ts 0),
		 * so the first loop sets one: a jump libobs takes as a restart.
		 * Every later loop must be seamless. */
		bool anchored = i != 0 && i != FIXTURE_FRAMES;
		int64_t step = anchored ? (int64_t)(sent_ts[i] - sent_ts[i - 1]) : FRAME_MS * 1000000LL;
		if (step != FRAME_MS * 1000000LL) {
			fprintf(stderr, "status threading: frame %u (pass %u) is %lld ns after the one before\n", i,
				i / FIXTURE_FRAMES + 1, (long long)step);
			wrong++;
		}
	}
	assert_int_equal(wrong, 0);
}

int main(int argc, char **argv)
{
	if (argc != 2)
		return 2;
	fixture_path = argv[1];
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(status_while_decoding_and_looping, test_setup, test_teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
