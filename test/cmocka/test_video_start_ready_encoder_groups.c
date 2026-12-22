/* C-source characterization of obs_video_start_ready_encoder_groups(), the
 * drain of the core's ready encoder groups that video_sleep() runs once per
 * frame (#7407). Preserve these assertions unchanged through the Rust port.
 *
 * The extracted fragment is compiled here with recording doubles for the
 * mutexes, the weak upgrade and release, the strong references, the divisor
 * alignment and the group start rule (obs_video_pacing_group_starts(), whose
 * own rule test_video_pacing_steps covers; the double applies that rule and
 * records its arguments). No OBS startup, graphics or video thread.
 *
 * Each case checks the exact call sequence:
 * - the core's encoder_group_mutex is held for the whole walk and the clear;
 * - each entry is upgraded, then its weak reference released, before the
 *   encoder is looked at; a dead entry is skipped after its release;
 * - a group-less encoder is only released;
 * - for a grouped encoder the group mutex is taken inside the core mutex; a
 *   group that starts gets the frame time as its start timestamp and a
 *   strong reference to each member, in order; the group mutex is released
 *   before any member is aligned with that timestamp and released, in order;
 *   then the upgraded encoder is released;
 * - a group that does not start writes nothing and aligns nothing;
 * - the list is emptied with its storage kept, and every mutex is released. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include "libobs/build/libobs.pch.h"

#define ENCODERS 4
#define GROUPS 2
#define LOG_SIZE 256

static struct obs_core_video video;
static struct obs_encoder encoders[ENCODERS];
static struct obs_weak_encoder weaks[ENCODERS];
static struct obs_encoder_group groups[GROUPS];
static obs_encoder_t *members[GROUPS][ENCODERS];
static bool core_locked;
static int group_locked = -1;
static uint64_t expected_start;
static char events[LOG_SIZE];

/* Appends one event: a letter, then the index when it is not negative. */
static void record(char kind, int index)
{
	size_t len = strlen(events);
	if (index < 0)
		snprintf(events + len, sizeof(events) - len, "%s%c", len ? " " : "", kind);
	else
		snprintf(events + len, sizeof(events) - len, "%s%c%d", len ? " " : "", kind, index);
}

static int encoder_index(const obs_encoder_t *encoder)
{
	for (int i = 0; i < ENCODERS; i++) {
		if (encoder == &encoders[i])
			return i;
	}
	fprintf(stderr, "unknown encoder %p\n", (const void *)encoder);
	fail();
	return -1;
}

static int group_index(const pthread_mutex_t *mutex)
{
	for (int i = 0; i < GROUPS; i++) {
		if (mutex == &groups[i].mutex)
			return i;
	}
	return -1;
}

static int record_lock(pthread_mutex_t *mutex)
{
	int group = group_index(mutex);
	if (group < 0) {
		assert_ptr_equal(mutex, &video.encoder_group_mutex);
		assert_false(core_locked);
		core_locked = true;
		record('L', -1);
	} else {
		/* A group mutex only inside the core mutex, never two at once. */
		assert_true(core_locked);
		assert_int_equal(group_locked, -1);
		group_locked = group;
		record('l', group);
	}
	return pthread_mutex_lock(mutex);
}

static int record_unlock(pthread_mutex_t *mutex)
{
	int group = group_index(mutex);
	if (group < 0) {
		assert_ptr_equal(mutex, &video.encoder_group_mutex);
		assert_true(core_locked);
		assert_int_equal(group_locked, -1);
		core_locked = false;
		record('U', -1);
	} else {
		assert_int_equal(group_locked, group);
		group_locked = -1;
		record('u', group);
	}
	return pthread_mutex_unlock(mutex);
}

static obs_encoder_t *record_upgrade(obs_weak_encoder_t *weak)
{
	assert_true(core_locked);
	int index = (int)(weak - weaks);
	assert_true(index >= 0 && index < ENCODERS);
	record('g', index);
	return weak->encoder;
}

static void record_weak_release(obs_weak_encoder_t *weak)
{
	assert_true(core_locked);
	record('w', (int)(weak - weaks));
}

static obs_encoder_t *record_get_ref(obs_encoder_t *encoder)
{
	/* Members are referenced under their group's mutex. */
	assert_int_not_equal(group_locked, -1);
	record('r', encoder_index(encoder));
	return encoder;
}

static void record_release(obs_encoder_t *encoder)
{
	assert_true(core_locked);
	assert_int_equal(group_locked, -1);
	record('x', encoder_index(encoder));
}

static void record_align(obs_encoder_t *encoder, uint64_t timestamp)
{
	/* Never under a group mutex (#2920): aligning takes video-io's input
	 * mutex, which the video thread holds while taking the group mutex. */
	assert_true(core_locked);
	assert_int_equal(group_locked, -1);
	for (int i = 0; i < GROUPS; i++) {
		assert_int_equal(pthread_mutex_trylock(&groups[i].mutex), 0);
		pthread_mutex_unlock(&groups[i].mutex);
	}
	assert_int_equal(pthread_mutex_trylock(&video.encoder_group_mutex), EBUSY);
	assert_int_equal(timestamp, expected_start);
	record('a', encoder_index(encoder));
}

static bool record_group_starts(uint32_t num_encoders_started, size_t num_encoders, uint64_t start_timestamp)
{
	assert_int_not_equal(group_locked, -1);
	assert_int_equal(num_encoders_started, groups[group_locked].num_encoders_started);
	assert_int_equal(num_encoders, groups[group_locked].encoders.num);
	assert_int_equal(start_timestamp, groups[group_locked].start_timestamp);
	record('p', -1);
	return num_encoders_started >= num_encoders && !start_timestamp;
}

#pragma push_macro("pthread_mutex_lock")
#pragma push_macro("pthread_mutex_unlock")
#undef pthread_mutex_lock
#undef pthread_mutex_unlock
#define pthread_mutex_lock record_lock
#define pthread_mutex_unlock record_unlock
#define obs_weak_encoder_get_encoder record_upgrade
#define obs_weak_encoder_release record_weak_release
#define obs_encoder_get_ref record_get_ref
#define obs_encoder_release record_release
#define obs_encoder_align_frame_rate_divisor record_align
#define obs_video_pacing_group_starts record_group_starts
#include "libobs/obs-video-start-ready-encoder-groups.c.h"
#undef obs_video_pacing_group_starts
#undef obs_encoder_align_frame_rate_divisor
#undef obs_encoder_release
#undef obs_encoder_get_ref
#undef obs_weak_encoder_release
#undef obs_weak_encoder_get_encoder
#undef pthread_mutex_unlock
#undef pthread_mutex_lock
#pragma pop_macro("pthread_mutex_unlock")
#pragma pop_macro("pthread_mutex_lock")

static int setup(void **unused)
{
	(void)unused;
	memset(&video, 0, sizeof(video));
	memset(encoders, 0, sizeof(encoders));
	memset(weaks, 0, sizeof(weaks));
	memset(groups, 0, sizeof(groups));
	memset(members, 0, sizeof(members));
	assert_int_equal(pthread_mutex_init(&video.encoder_group_mutex, NULL), 0);
	for (int i = 0; i < GROUPS; i++)
		assert_int_equal(pthread_mutex_init(&groups[i].mutex, NULL), 0);
	for (int i = 0; i < ENCODERS; i++)
		weaks[i].encoder = &encoders[i];
	core_locked = false;
	group_locked = -1;
	expected_start = 0;
	events[0] = '\0';
	return 0;
}

static int teardown(void **unused)
{
	(void)unused;
	da_free(video.ready_encoder_groups);
	pthread_mutex_destroy(&video.encoder_group_mutex);
	for (int i = 0; i < GROUPS; i++)
		pthread_mutex_destroy(&groups[i].mutex);
	return 0;
}

static void queue(int index)
{
	obs_weak_encoder_t *weak = &weaks[index];
	da_push_back(video.ready_encoder_groups, &weak);
}

static void join(int encoder, int group)
{
	struct obs_encoder_group *g = &groups[group];
	encoders[encoder].encoder_group = g;
	members[group][g->encoders.num] = &encoders[encoder];
	g->encoders.array = members[group];
	g->encoders.num++;
	g->encoders.capacity = ENCODERS;
}

/* Runs the drain and checks the trace and the emptied list. */
static void drain(uint64_t frame_time, const char *expected)
{
	void *storage = video.ready_encoder_groups.array;
	size_t capacity = video.ready_encoder_groups.capacity;
	expected_start = frame_time;
	obs_video_start_ready_encoder_groups(&video, frame_time);
	assert_string_equal(events, expected);
	assert_false(core_locked);
	assert_int_equal(group_locked, -1);
	assert_int_equal(video.ready_encoder_groups.num, 0);
	assert_ptr_equal(video.ready_encoder_groups.array, storage);
	assert_int_equal(video.ready_encoder_groups.capacity, capacity);
	assert_int_equal(pthread_mutex_trylock(&video.encoder_group_mutex), 0);
	pthread_mutex_unlock(&video.encoder_group_mutex);
}

static void test_empty_list_locks_and_unlocks(void **state)
{
	(void)state;
	drain(1000, "L U");
}

static void test_dead_entry_is_released_and_skipped(void **state)
{
	(void)state;
	weaks[0].encoder = NULL;
	queue(0);
	drain(1000, "L g0 w0 U");
}

static void test_groupless_encoder_is_only_released(void **state)
{
	(void)state;
	queue(1);
	drain(1000, "L g1 w1 x1 U");
}

static void test_group_that_starts_aligns_after_its_unlock(void **state)
{
	(void)state;
	join(1, 0);
	join(2, 0);
	groups[0].num_encoders_started = 2;
	queue(2);
	drain(4242, "L g2 w2 l0 p r1 r2 u0 a1 x1 a2 x2 x2 U");
	assert_int_equal(groups[0].start_timestamp, 4242);
	assert_int_equal(groups[0].num_encoders_started, 2);
	assert_int_equal(groups[0].encoders.num, 2);
}

static void test_group_not_all_started_does_not_start(void **state)
{
	(void)state;
	join(1, 0);
	join(2, 0);
	groups[0].num_encoders_started = 1;
	queue(1);
	drain(4242, "L g1 w1 l0 p u0 x1 U");
	assert_int_equal(groups[0].start_timestamp, 0);
}

static void test_group_already_started_keeps_its_timestamp(void **state)
{
	(void)state;
	join(1, 0);
	groups[0].num_encoders_started = 1;
	groups[0].start_timestamp = 77;
	queue(1);
	drain(4242, "L g1 w1 l0 p u0 x1 U");
	assert_int_equal(groups[0].start_timestamp, 77);
}

static void test_second_entry_of_a_started_group_does_nothing(void **state)
{
	(void)state;
	join(1, 0);
	join(2, 0);
	groups[0].num_encoders_started = 2;
	queue(1);
	queue(2);
	drain(9, "L g1 w1 l0 p r1 r2 u0 a1 x1 a2 x2 x1 g2 w2 l0 p u0 x2 U");
	assert_int_equal(groups[0].start_timestamp, 9);
}

static void test_mixed_entries_run_in_list_order(void **state)
{
	(void)state;
	join(3, 1);
	groups[1].num_encoders_started = 1;
	weaks[0].encoder = NULL;
	queue(3);
	queue(0);
	queue(1);
	drain(31, "L g3 w3 l1 p r3 u1 a3 x3 x3 g0 w0 g1 w1 x1 U");
	assert_int_equal(groups[1].start_timestamp, 31);
	assert_int_equal(groups[0].start_timestamp, 0);
}

static void test_a_second_drain_finds_the_list_empty(void **state)
{
	(void)state;
	queue(1);
	drain(5, "L g1 w1 x1 U");
	events[0] = '\0';
	drain(6, "L U");
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(test_empty_list_locks_and_unlocks, setup, teardown),
		cmocka_unit_test_setup_teardown(test_dead_entry_is_released_and_skipped, setup, teardown),
		cmocka_unit_test_setup_teardown(test_groupless_encoder_is_only_released, setup, teardown),
		cmocka_unit_test_setup_teardown(test_group_that_starts_aligns_after_its_unlock, setup, teardown),
		cmocka_unit_test_setup_teardown(test_group_not_all_started_does_not_start, setup, teardown),
		cmocka_unit_test_setup_teardown(test_group_already_started_keeps_its_timestamp, setup, teardown),
		cmocka_unit_test_setup_teardown(test_second_entry_of_a_started_group_does_nothing, setup, teardown),
		cmocka_unit_test_setup_teardown(test_mixed_entries_run_in_list_order, setup, teardown),
		cmocka_unit_test_setup_teardown(test_a_second_drain_finds_the_list_empty, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
