/* The hotkey name and description setters hold the hotkey mutex (#7945).
 *
 * obs_hotkey_set_name(), obs_hotkey_set_description(),
 * obs_hotkey_pair_set_names() and obs_hotkey_pair_set_descriptions() looked
 * up the hotkey or pair in the registry and changed it without the hotkey
 * mutex. Another thread that unregisters hotkeys holds the mutex while it
 * unlinks and frees entries, so a setter could walk over or write into a
 * freed entry (ThreadSanitizer saw it in test_lifecycle_stress:
 * obs_sceneitem_group_ungroup() renames a duplicated item's hotkey pair while
 * the destroy thread unregisters a source's hotkeys).
 *
 * The check is deterministic, without a sanitizer: a hotkey callback runs
 * with the hotkey mutex held (obs_hotkey_trigger_routed_callback() with
 * callback rerouting on, as the frontend's router and obs-websocket's
 * TriggerHotkeyByName call it). Inside it, a second thread calls the four
 * setters. A setter that takes the mutex waits until the callback returns,
 * so the callback still sees the old strings when it gives up waiting. A
 * setter without the lock finishes at once, and the callback sees the new
 * strings.
 *
 * It links the real libobs and uses only the public API, so it covers the
 * C reference and the hybrid libobs alike. Run under xvfb-run on Linux:
 * obs_startup needs a display there. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs.h>
#include <util/threading.h>

/* How long the callback holds the mutex while it waits for the setters. A
 * setter without the lock is done in microseconds. */
#define HOLD_MS 500

static obs_hotkey_id holder = OBS_INVALID_HOTKEY_ID;
static obs_hotkey_id target = OBS_INVALID_HOTKEY_ID;
static obs_hotkey_pair_id pair = OBS_INVALID_HOTKEY_PAIR_ID;
static obs_hotkey_t *target_key;
static obs_hotkey_t *pair_keys[2];

static os_event_t *setters_done;
static pthread_t setter_thread;
static bool setter_started;

/* What the callback saw while it held the mutex. */
static bool done_while_held;
static char held_name[64];
static char held_description[64];
static char held_pair_names[2][64];
static char held_pair_descriptions[2][64];

static void copy(char *dst, const char *src)
{
	snprintf(dst, 64, "%s", src ? src : "(null)");
}

static void *call_setters(void *data)
{
	(void)data;
	obs_hotkey_set_name(target, "test.lock.target.new");
	obs_hotkey_set_description(target, "target new");
	obs_hotkey_pair_set_names(pair, "test.lock.pair.first.new", "test.lock.pair.second.new");
	obs_hotkey_pair_set_descriptions(pair, "pair first new", "pair second new");
	os_event_signal(setters_done);
	return NULL;
}

static void hold_mutex(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	if (!pressed)
		return;

	setter_started = pthread_create(&setter_thread, NULL, call_setters, NULL) == 0;
	done_while_held = os_event_timedwait(setters_done, HOLD_MS) == 0;
	copy(held_name, obs_hotkey_get_name(target_key));
	copy(held_description, obs_hotkey_get_description(target_key));
	for (int half = 0; half < 2; half++) {
		copy(held_pair_names[half], obs_hotkey_get_name(pair_keys[half]));
		copy(held_pair_descriptions[half], obs_hotkey_get_description(pair_keys[half]));
	}
}

static void unused(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
}

static bool unused_pair(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
	return false;
}

struct find {
	const char *name;
	obs_hotkey_t *key;
};

static bool find_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	struct find *find = data;
	if (strcmp(obs_hotkey_get_name(key), find->name) != 0)
		return true;
	find->key = key;
	return false;
}

static obs_hotkey_t *hotkey_named(const char *name)
{
	struct find find = {name, NULL};
	obs_enum_hotkeys(find_hotkey, &find);
	return find.key;
}

static int setup(void **state)
{
	(void)state;
	done_while_held = false;
	setter_started = false;
	assert_int_equal(os_event_init(&setters_done, OS_EVENT_TYPE_MANUAL), 0);
	holder = obs_hotkey_register_frontend("test.lock.holder", "holder", hold_mutex, NULL);
	target = obs_hotkey_register_frontend("test.lock.target", "target old", unused, NULL);
	pair = obs_hotkey_pair_register_frontend("test.lock.pair.first", "pair first old", "test.lock.pair.second",
						 "pair second old", unused_pair, unused_pair, NULL, NULL);
	assert_int_not_equal(holder, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(target, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(pair, OBS_INVALID_HOTKEY_PAIR_ID);
	target_key = hotkey_named("test.lock.target");
	pair_keys[0] = hotkey_named("test.lock.pair.first");
	pair_keys[1] = hotkey_named("test.lock.pair.second");
	assert_non_null(target_key);
	assert_non_null(pair_keys[0]);
	assert_non_null(pair_keys[1]);
	obs_hotkey_enable_callback_rerouting(true);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_hotkey_enable_callback_rerouting(false);
	obs_hotkey_unregister(holder);
	obs_hotkey_unregister(target);
	obs_hotkey_pair_unregister(pair);
	os_event_destroy(setters_done);
	holder = target = OBS_INVALID_HOTKEY_ID;
	pair = OBS_INVALID_HOTKEY_PAIR_ID;
	return 0;
}

static void setters_wait_for_the_hotkey_mutex(void **state)
{
	(void)state;
	obs_hotkey_trigger_routed_callback(holder, true);
	assert_true(setter_started);
	pthread_join(setter_thread, NULL);

	if (done_while_held)
		fprintf(stderr, "the setters finished while a hotkey callback held the hotkey mutex\n");
	assert_false(done_while_held);
	assert_string_equal(held_name, "test.lock.target");
	assert_string_equal(held_description, "target old");
	assert_string_equal(held_pair_names[0], "test.lock.pair.first");
	assert_string_equal(held_pair_names[1], "test.lock.pair.second");
	assert_string_equal(held_pair_descriptions[0], "pair first old");
	assert_string_equal(held_pair_descriptions[1], "pair second old");

	/* After the callback returned, the setters ran. */
	assert_string_equal(obs_hotkey_get_name(target_key), "test.lock.target.new");
	assert_string_equal(obs_hotkey_get_description(target_key), "target new");
	assert_string_equal(obs_hotkey_get_name(pair_keys[0]), "test.lock.pair.first.new");
	assert_string_equal(obs_hotkey_get_name(pair_keys[1]), "test.lock.pair.second.new");
	assert_string_equal(obs_hotkey_get_description(pair_keys[0]), "pair first new");
	assert_string_equal(obs_hotkey_get_description(pair_keys[1]), "pair second new");
}

/* Without a callback holding the mutex, the setters return at once: the lock
 * is taken and given back, and an unknown ID still changes nothing. */
static void setters_without_contention(void **state)
{
	(void)state;
	call_setters(NULL);
	assert_string_equal(obs_hotkey_get_name(target_key), "test.lock.target.new");
	assert_string_equal(obs_hotkey_get_description(pair_keys[1]), "pair second new");

	obs_hotkey_set_name(OBS_INVALID_HOTKEY_ID, "x");
	obs_hotkey_set_description(target + 1000, "x");
	obs_hotkey_pair_set_names(OBS_INVALID_HOTKEY_PAIR_ID, "x", "y");
	obs_hotkey_pair_set_descriptions(pair + 1000, "x", "y");
	assert_string_equal(obs_hotkey_get_name(target_key), "test.lock.target.new");
	assert_string_equal(obs_hotkey_get_description(target_key), "target new");
	assert_string_equal(obs_hotkey_get_name(pair_keys[0]), "test.lock.pair.first.new");
	assert_string_equal(obs_hotkey_get_description(pair_keys[0]), "pair first new");

	/* The setters gave the mutex back: a routed callback still runs. */
	obs_hotkey_trigger_routed_callback(holder, true);
	assert_true(setter_started);
	pthread_join(setter_thread, NULL);
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL)) {
		puts("obs_startup failed, skipping");
		return 0;
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(setters_wait_for_the_hotkey_mutex, setup, teardown),
		cmocka_unit_test_setup_teardown(setters_without_contention, setup, teardown),
	};
	int rc = cmocka_run_group_tests(tests, NULL, NULL);
	obs_shutdown();
	return rc;
}
