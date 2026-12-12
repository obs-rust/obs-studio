/* Characterization of pause_reset(), video_pause_check() and
 * audio_pause_check() (libobs/obs-encoder-pause-check.c.h) before their
 * Rust port (#6670), on a stand-alone struct pause_data and struct
 * audio_data: no pause, a frame before, at, inside and at the end of a
 * pause, an audio buffer passed, cut at the pause start, dropped whole and
 * cut at the pause end (each plane advanced up to the first NULL one,
 * stamped with the pause start), the offset taken off every buffer, the
 * truncating conversions, and the reset.
 *
 * The functions are hidden in libobs. test_encoder_pause_check compiles the
 * C source (and the C decisions of obs-encoder-rec.c.h) into itself;
 * test_encoder_pause_check_rust links the same file against the Rust
 * archive and the real private adapters. Both build with
 * pthread_mutex_lock/unlock renamed to the recorders below, so each call is
 * checked to take the record's mutex once and release it once. The inputs
 * where the Rust decisions differ on purpose (a video frame past a set
 * pause end that never lands on it, a buffer after a set pause end; see
 * rust/obs-output/src/encoder_pause.rs) are not covered. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <stdint.h>
#include <string.h>
#include "obs-internal.h"

#define SEC 1000000000ULL
#define RATE 48000
/* 1024 frames at 48 kHz are 21333333 ns (truncated). */
#define FRAMES 1024
#define DURATION 21333333ULL
/* 10 ms at 48 kHz. */
#define CUT_NS 10000000ULL
#define CUT_FRAMES 480

static struct pause_data rec;
static unsigned lock_calls, unlock_calls;
static bool locked;

int pause_check_record_lock(pthread_mutex_t *mutex);
int pause_check_record_unlock(pthread_mutex_t *mutex);

int pause_check_record_lock(pthread_mutex_t *mutex)
{
	assert_ptr_equal(mutex, &rec.mutex);
	assert_false(locked);
	assert_int_equal(lock_calls, 0);
	lock_calls++;
	locked = true;
	return 0;
}

int pause_check_record_unlock(pthread_mutex_t *mutex)
{
	assert_ptr_equal(mutex, &rec.mutex);
	assert_true(locked);
	assert_int_equal(unlock_calls, 0);
	unlock_calls++;
	locked = false;
	return 0;
}

static void set_pause(uint64_t ts_start, uint64_t ts_end, uint64_t ts_offset)
{
	memset(&rec, 0, sizeof(rec));
	rec.ts_start = ts_start;
	rec.ts_end = ts_end;
	rec.ts_offset = ts_offset;
	lock_calls = 0;
	unlock_calls = 0;
	locked = false;
}

static void assert_locked_once(void)
{
	assert_int_equal(lock_calls, 1);
	assert_int_equal(unlock_calls, 1);
	assert_false(locked);
	lock_calls = 0;
	unlock_calls = 0;
}

static void assert_times(uint64_t last_video_ts, uint64_t ts_start, uint64_t ts_end, uint64_t ts_offset)
{
	assert_true(rec.last_video_ts == last_video_ts);
	assert_true(rec.ts_start == ts_start);
	assert_true(rec.ts_end == ts_end);
	assert_true(rec.ts_offset == ts_offset);
}

static bool video(uint64_t ts)
{
	bool ignore = video_pause_check(&rec, ts);
	assert_locked_once();
	return ignore;
}

/* Planes point into one byte array, plane i at offset 0x100 * i. */
static uint8_t samples[MAX_AV_PLANES * 0x100 + 0x10000];

static void set_audio(struct audio_data *data, size_t planes, uint32_t frames, uint64_t timestamp)
{
	memset(data, 0, sizeof(*data));
	for (size_t i = 0; i < planes; i++)
		data->data[i] = samples + 0x100 * i;
	data->frames = frames;
	data->timestamp = timestamp;
}

static bool audio_at(struct audio_data *data, size_t sample_rate)
{
	bool ignore = audio_pause_check(&rec, data, sample_rate, sizeof(float));
	assert_locked_once();
	return ignore;
}

static bool audio(struct audio_data *data)
{
	return audio_at(data, RATE);
}

static void assert_planes(const struct audio_data *data, size_t planes, size_t advanced)
{
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		if (i < planes)
			assert_ptr_equal(data->data[i], samples + 0x100 * i + advanced);
		else
			assert_null(data->data[i]);
	}
}

static void reset_clears_all_four_times(void **state)
{
	(void)state;
	set_pause(5, 6, 7);
	rec.last_video_ts = 4;
	pause_reset(&rec);
	assert_locked_once();
	assert_times(0, 0, 0, 0);
}

static void video_without_pause_passes(void **state)
{
	(void)state;
	set_pause(0, 0, 0);
	assert_false(video(42));
	assert_times(42, 0, 0, 0);
	/* A frame stamped 0 with no pause passes too. */
	assert_false(video(0));
	assert_times(0, 0, 0, 0);
}

static void video_before_the_pause_passes(void **state)
{
	(void)state;
	set_pause(SEC, 0, 0);
	assert_false(video(SEC - 1));
	assert_times(SEC - 1, SEC, 0, 0);
}

static void video_at_and_inside_the_pause_is_dropped(void **state)
{
	(void)state;
	const uint64_t stamps[] = {SEC, SEC + 1, 3 * SEC};
	for (size_t i = 0; i < sizeof(stamps) / sizeof(stamps[0]); i++) {
		set_pause(SEC, 0, 9);
		assert_true(video(stamps[i]));
		assert_times(stamps[i], SEC, 0, 9);
	}
	/* A set end not reached yet still drops the frame. */
	set_pause(SEC, 2 * SEC, 0);
	assert_true(video(2 * SEC - 1));
	assert_times(2 * SEC - 1, SEC, 2 * SEC, 0);
}

static void video_at_the_pause_end_ends_the_pause(void **state)
{
	(void)state;
	set_pause(SEC, 2 * SEC, 5);
	assert_false(video(2 * SEC));
	assert_times(2 * SEC, 0, 0, 5);
	/* The pause is over: the next frame passes. */
	assert_false(video(2 * SEC + 1));
	assert_times(2 * SEC + 1, 0, 0, 5);
}

static void audio_without_pause_takes_the_offset_off(void **state)
{
	(void)state;
	struct audio_data data;
	set_pause(0, 0, 100);
	set_audio(&data, 2, FRAMES, SEC);
	assert_false(audio(&data));
	assert_planes(&data, 2, 0);
	assert_int_equal(data.frames, FRAMES);
	assert_true(data.timestamp == SEC - 100);
	assert_times(0, 0, 0, 100);

	/* With no pause a zero sample rate is never divided by. */
	set_pause(0, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio_at(&data, 0));
	assert_true(data.timestamp == SEC);
}

static void audio_before_the_pause_passes(void **state)
{
	(void)state;
	struct audio_data data;
	set_pause(SEC + DURATION + 1, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio(&data));
	assert_planes(&data, 1, 0);
	assert_int_equal(data.frames, FRAMES);
	assert_true(data.timestamp == SEC);
	assert_times(0, SEC + DURATION + 1, 0, 0);
}

static void audio_cut_at_the_pause_start(void **state)
{
	(void)state;
	struct audio_data data;
	set_pause(SEC + CUT_NS, 0, 7);
	set_audio(&data, 2, FRAMES, SEC);
	assert_false(audio(&data));
	/* The frames before the start stay; nothing else moves. */
	assert_int_equal(data.frames, CUT_FRAMES);
	assert_planes(&data, 2, 0);
	assert_true(data.timestamp == SEC - 7);
	assert_times(0, SEC + CUT_NS, 0, 7);

	/* The start on the first frame keeps nothing: dropped. */
	set_pause(SEC, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_true(audio(&data));
	assert_int_equal(data.frames, 0);
	assert_true(data.timestamp == SEC);

	/* The start on the buffer's end: 21333333 ns back to frames is 1023. */
	set_pause(SEC + DURATION, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio(&data));
	assert_int_equal(data.frames, FRAMES - 1);
}

static void audio_inside_the_pause_is_dropped(void **state)
{
	(void)state;
	struct audio_data data;
	set_pause(SEC / 2, 0, 3);
	set_audio(&data, 2, FRAMES, SEC);
	assert_true(audio(&data));
	assert_int_equal(data.frames, FRAMES);
	assert_planes(&data, 2, 0);
	assert_true(data.timestamp == SEC - 3);
	assert_times(0, SEC / 2, 0, 3);

	/* A set end after the buffer drops it too. */
	set_pause(SEC / 2, 2 * SEC, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_true(audio(&data));
	assert_times(0, SEC / 2, 2 * SEC, 0);
}

static void audio_cut_at_the_pause_end(void **state)
{
	(void)state;
	struct audio_data data;
	const size_t bytes = CUT_FRAMES * sizeof(float);
	set_pause(SEC / 2, SEC + CUT_NS, 11);
	set_audio(&data, 3, FRAMES, SEC);
	assert_false(audio(&data));
	assert_planes(&data, 3, bytes);
	assert_int_equal(data.frames, FRAMES - CUT_FRAMES);
	/* Stamped with the pause start, then the offset is taken off
	 * (characterized, not endorsed: the buffer's own time is lost). */
	assert_true(data.timestamp == SEC / 2 - 11);
	assert_times(0, 0, 0, 11);

	/* Every plane set: all of them move. */
	set_pause(SEC / 2, SEC + CUT_NS, 0);
	set_audio(&data, MAX_AV_PLANES, FRAMES, SEC);
	assert_false(audio(&data));
	assert_planes(&data, MAX_AV_PLANES, bytes);

	/* The first NULL plane stops the advance. */
	set_pause(SEC / 2, SEC + CUT_NS, 0);
	set_audio(&data, MAX_AV_PLANES, FRAMES, SEC);
	data.data[2] = NULL;
	assert_false(audio(&data));
	assert_ptr_equal(data.data[0], samples + bytes);
	assert_ptr_equal(data.data[1], samples + 0x100 + bytes);
	assert_null(data.data[2]);
	for (size_t i = 3; i < MAX_AV_PLANES; i++)
		assert_ptr_equal(data.data[i], samples + 0x100 * i);

	/* No plane at all: nothing moves, the rest is still cut. */
	set_pause(SEC / 2, SEC + CUT_NS, 0);
	set_audio(&data, 0, FRAMES, SEC);
	assert_false(audio(&data));
	assert_planes(&data, 0, 0);
	assert_int_equal(data.frames, FRAMES - CUT_FRAMES);
	assert_times(0, 0, 0, 0);
}

static void audio_with_the_end_on_either_end_of_it(void **state)
{
	(void)state;
	struct audio_data data;
	/* On the buffer's end: the cut truncates to 1023, one frame is left. */
	set_pause(SEC / 2, SEC + DURATION, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio(&data));
	assert_int_equal(data.frames, 1);
	assert_planes(&data, 1, 1023 * sizeof(float));
	assert_times(0, 0, 0, 0);

	/* On the buffer's first frame: nothing is cut. */
	set_pause(SEC / 2, SEC, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio(&data));
	assert_int_equal(data.frames, FRAMES);
	assert_planes(&data, 1, 0);
	assert_true(data.timestamp == SEC / 2);
	assert_times(0, 0, 0, 0);

	/* At 50 kHz a frame is exactly 20000 ns: the end on a one-frame
	 * buffer's end cuts its only frame, and the buffer is dropped. */
	set_pause(SEC / 2, SEC + 20000, 0);
	set_audio(&data, 1, 1, SEC);
	assert_true(audio_at(&data, 50000));
	assert_int_equal(data.frames, 0);
	assert_planes(&data, 1, sizeof(float));
	assert_times(0, 0, 0, 0);
}

static void audio_offset_wraps_on_every_path(void **state)
{
	(void)state;
	/* Off, after, inside, cut at the start, cut at the end. */
	const uint64_t starts[] = {0, 2 * SEC, SEC / 2, SEC + CUT_NS, SEC / 2};
	const uint64_t ends[] = {0, 0, 0, 0, SEC + CUT_NS};
	for (size_t i = 0; i < sizeof(starts) / sizeof(starts[0]); i++) {
		struct audio_data data;
		set_pause(starts[i], ends[i], SEC + 5);
		set_audio(&data, 1, FRAMES, SEC);
		audio(&data);
		uint64_t stamped = ends[i] ? SEC / 2 : SEC;
		assert_true(data.timestamp == stamped - (SEC + 5));
		assert_true(rec.ts_offset == SEC + 5);
	}
}

static void audio_conversions_truncate(void **state)
{
	(void)state;
	struct audio_data data;
	/* 44.1 kHz: 1024 frames are 23219954 ns; a 1 ms cut is 44 frames. */
	set_pause(SEC + 1000000, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio_at(&data, 44100));
	assert_int_equal(data.frames, 44);

	set_pause(SEC + 23219955, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio_at(&data, 44100));
	assert_int_equal(data.frames, FRAMES);

	set_pause(SEC + 23219954, 0, 0);
	set_audio(&data, 1, FRAMES, SEC);
	assert_false(audio_at(&data, 44100));
	assert_int_equal(data.frames, FRAMES - 1);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(reset_clears_all_four_times),
		cmocka_unit_test(video_without_pause_passes),
		cmocka_unit_test(video_before_the_pause_passes),
		cmocka_unit_test(video_at_and_inside_the_pause_is_dropped),
		cmocka_unit_test(video_at_the_pause_end_ends_the_pause),
		cmocka_unit_test(audio_without_pause_takes_the_offset_off),
		cmocka_unit_test(audio_before_the_pause_passes),
		cmocka_unit_test(audio_cut_at_the_pause_start),
		cmocka_unit_test(audio_inside_the_pause_is_dropped),
		cmocka_unit_test(audio_cut_at_the_pause_end),
		cmocka_unit_test(audio_with_the_end_on_either_end_of_it),
		cmocka_unit_test(audio_offset_wraps_on_every_path),
		cmocka_unit_test(audio_conversions_truncate),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
