/* obs_enum_sources() calls back without the lock of the source list (#8020).
 *
 * It used to hold the lock during the whole walk. A callback that locks a scene
 * then takes the two locks in the opposite order to code that runs with a scene
 * locked and looks up a source, and two threads can deadlock.
 *
 * The cases put the steps in order with events: another thread uses the list
 * while a callback runs, and the callback waits for it with a time limit.
 * Nothing deadlocks when a case fails, only the wait ends.
 *
 * The original C holds the lock, and obs_reset_source_uuids() frees the old
 * strings there, so these cases skip against the C reference.
 * OBS_TEST_C_REFERENCE_BUGS=1 runs them there too, to show it. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* dladdr() */
#endif
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "enum_unlocked_test_source"
#define SOURCES 3
#define MAX_VISITS 32
#define LIMIT_MS 5000

static const char *type_name(void *unused)
{
	(void)unused;
	return "enum unlocked test source";
}

static void *type_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void type_destroy(void *data)
{
	(void)data;
}

static const struct obs_source_info source_info = {
	.id = SOURCE_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.get_name = type_name,
	.create = type_create,
	.destroy = type_destroy,
};

static bool c_reference;

/* Both C reference builds: libobs-c-reference/ and obs-c-reference/. */
static bool loaded_c_reference(void)
{
	Dl_info info;
	return dladdr((void *)obs_startup, &info) && info.dli_fname && strstr(info.dli_fname, "obs-c-reference");
}

static void require_unlocked_callbacks(void)
{
	if (c_reference && !getenv("OBS_TEST_C_REFERENCE_BUGS")) {
		fprintf(stderr, "skipped: the C reference holds the lock\n");
		skip();
	}
}

/* One use of the source list on another thread. */
struct other_thread {
	pthread_t thread;
	os_event_t *done;
	bool started;
	bool in_time;
	obs_source_t *created;
};

static void *look_up(void *param)
{
	struct other_thread *other = param;
	obs_source_release(obs_get_source_by_name("no such source"));
	os_event_signal(other->done);
	return NULL;
}

static void *create(void *param)
{
	struct other_thread *other = param;
	other->created = obs_source_create(SOURCE_ID, "by another thread", NULL, NULL);
	os_event_signal(other->done);
	return NULL;
}

static void *rename_last(void *param)
{
	struct other_thread *other = param;
	obs_source_t *source = obs_get_source_by_name("source 2");
	obs_source_set_name(source, "renamed");
	obs_source_release(source);
	os_event_signal(other->done);
	return NULL;
}

/* Runs inside libobs: notes the result and does not assert. */
static void run_beside(struct other_thread *other, void *(*run)(void *))
{
	other->started = os_event_init(&other->done, OS_EVENT_TYPE_MANUAL) == 0 &&
			 pthread_create(&other->thread, NULL, run, other) == 0;
	other->in_time = other->started && os_event_timedwait(other->done, LIMIT_MS) == 0;
}

static void finish(struct other_thread *other)
{
	assert_true(other->started);
	assert_int_equal(pthread_join(other->thread, NULL), 0);
	os_event_destroy(other->done);
}

struct walk {
	obs_source_t *sources[SOURCES];
	obs_source_t *seen[MAX_VISITS];
	size_t visits;
	/* At the first visit. */
	void *(*beside)(void *);
	struct other_thread other;
	bool release_last;
};

static bool on_source(void *param, obs_source_t *source)
{
	struct walk *walk = param;
	size_t visit = walk->visits++;
	walk->seen[visit] = source;
	if (visit == 0 && walk->beside)
		run_beside(&walk->other, walk->beside);
	if (visit == 0 && walk->release_last) {
		obs_source_release(walk->sources[SOURCES - 1]);
		walk->sources[SOURCES - 1] = NULL;
	}
	return walk->visits < MAX_VISITS;
}

static void populate(struct walk *walk)
{
	for (size_t i = 0; i < SOURCES; i++) {
		char name[16];
		snprintf(name, sizeof(name), "source %u", (unsigned)i);
		walk->sources[i] = obs_source_create(SOURCE_ID, name, NULL, NULL);
		assert_non_null(walk->sources[i]);
	}
}

/* The walk gave back every reference: the last ones go here. */
static void clear(struct walk *walk)
{
	obs_weak_source_t *weak[SOURCES] = {0};
	for (size_t i = 0; i < SOURCES; i++) {
		if (walk->sources[i])
			weak[i] = obs_source_get_weak_source(walk->sources[i]);
		obs_source_release(walk->sources[i]);
	}
	obs_source_release(walk->other.created);
	obs_wait_for_destroy_queue();
	for (size_t i = 0; i < SOURCES; i++) {
		if (weak[i])
			assert_true(obs_weak_source_expired(weak[i]));
		obs_weak_source_release(weak[i]);
	}
}

static void assert_oldest_first(const struct walk *walk, size_t count)
{
	for (size_t i = 0; i < count; i++)
		assert_ptr_equal(walk->seen[i], walk->sources[i]);
}

static void another_thread_looks_up_a_source(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	struct walk walk = {.beside = look_up};
	populate(&walk);
	obs_enum_sources(on_source, &walk);
	finish(&walk.other);
	assert_true(walk.other.in_time);
	assert_int_equal(walk.visits, SOURCES);
	assert_oldest_first(&walk, SOURCES);
	clear(&walk);
}

/* As a scene that is created while a scene collection is saved. */
static void another_thread_creates_a_source(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	struct walk walk = {.beside = create};
	populate(&walk);
	obs_enum_sources(on_source, &walk);
	finish(&walk.other);
	assert_true(walk.other.in_time);
	assert_int_equal(walk.visits, SOURCES + 1);
	assert_oldest_first(&walk, SOURCES);
	assert_non_null(walk.other.created);
	assert_ptr_equal(walk.seen[SOURCES], walk.other.created);
	clear(&walk);
}

static void another_thread_renames_a_source(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	struct walk walk = {.beside = rename_last};
	populate(&walk);
	obs_enum_sources(on_source, &walk);
	finish(&walk.other);
	assert_true(walk.other.in_time);
	assert_int_equal(walk.visits, SOURCES);
	assert_oldest_first(&walk, SOURCES);
	assert_string_equal(obs_source_get_name(walk.sources[2]), "renamed");
	clear(&walk);
}

static void a_source_destroyed_before_its_turn_is_skipped(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	struct walk walk = {.release_last = true};
	populate(&walk);
	obs_enum_sources(on_source, &walk);
	assert_int_equal(walk.visits, SOURCES - 1);
	assert_oldest_first(&walk, SOURCES - 1);
	clear(&walk);
}

/* The walk holds the last reference to the group. Its release destroys the
 * group, which sends the canvas's "source_remove" on this thread. */
static void on_group_leaves(void *param, calldata_t *cd)
{
	(void)cd;
	run_beside(param, look_up);
}

static bool release_group(void *param, obs_source_t *source)
{
	obs_source_t **group = param;
	if (source == *group) {
		obs_source_release(source);
		*group = NULL;
	}
	return true;
}

static void the_last_reference_goes_without_the_lock(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	obs_canvas_t *canvas = obs_get_main_canvas();
	obs_source_t *group = obs_source_create("group", "group", NULL, NULL);
	assert_non_null(group);
	obs_weak_source_t *weak = obs_source_get_weak_source(group);
	signal_handler_t *signals = obs_canvas_get_signal_handler(canvas);
	struct other_thread other = {0};
	signal_handler_connect(signals, "source_remove", on_group_leaves, &other);

	obs_enum_sources(release_group, &group);
	signal_handler_disconnect(signals, "source_remove", on_group_leaves, &other);
	assert_null(group);
	finish(&other);
	assert_true(other.in_time);
	obs_wait_for_destroy_queue();
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
	obs_canvas_release(canvas);
}

/* A callback reads a UUID without the lock now, so a reset on another thread
 * must leave the old string alone until the source goes. The allocations after
 * the reset would reuse its memory. */
static void a_reset_keeps_the_old_uuid_strings(void **state)
{
	(void)state;
	require_unlocked_callbacks();
	struct walk walk = {0};
	populate(&walk);
	const char *old = obs_source_get_uuid(walk.sources[0]);
	char *copy = bstrdup(old);
	obs_reset_source_uuids();
	assert_string_not_equal(obs_source_get_uuid(walk.sources[0]), copy);

	void *blocks[64];
	for (size_t i = 0; i < OBS_COUNTOF(blocks); i++) {
		blocks[i] = bmalloc(UUID_STR_LENGTH + 1);
		memset(blocks[i], '?', UUID_STR_LENGTH + 1);
	}
	bool kept = memcmp(old, copy, strlen(copy) + 1) == 0;
	for (size_t i = 0; i < OBS_COUNTOF(blocks); i++)
		bfree(blocks[i]);
	bfree(copy);
	assert_true(kept);
	clear(&walk);
}

static int setup(void **state)
{
	(void)state;
	c_reference = loaded_c_reference();
	if (!obs_startup("en-US", NULL, NULL))
		return -1;
	obs_register_source(&source_info);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(another_thread_looks_up_a_source, setup, teardown),
		cmocka_unit_test_setup_teardown(another_thread_creates_a_source, setup, teardown),
		cmocka_unit_test_setup_teardown(another_thread_renames_a_source, setup, teardown),
		cmocka_unit_test_setup_teardown(a_source_destroyed_before_its_turn_is_skipped, setup, teardown),
		cmocka_unit_test_setup_teardown(the_last_reference_goes_without_the_lock, setup, teardown),
		cmocka_unit_test_setup_teardown(a_reset_keeps_the_old_uuid_strings, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
