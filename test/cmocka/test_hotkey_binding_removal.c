/* Removing one hotkey's bindings (obs-rust/obs-studio#6516).
 *
 * remove_bindings() (libobs/obs-hotkey.c.h) runs when a hotkey is
 * unregistered and on every load of its bindings. It used to find and erase
 * one binding at a time: a scan and a memmove each, quadratic in the number
 * of bindings, with the hotkey mutex held. It also erased by an index it
 * found before releasing the binding, and a release runs the hotkey's
 * callback, which may load other hotkeys' bindings and so move the array.
 * Removal now releases first, then drops this hotkey's bindings in one pass,
 * keeping the others in order.
 *
 * Links the real libobs (obs_startup). Run under xvfb-run on Linux:
 * obs_startup needs a display there. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <obs.h>

#define OTHER_BINDINGS 32

static void noop_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
}

static obs_hotkey_id register_hotkey(const char *name)
{
	obs_hotkey_id id = obs_hotkey_register_frontend(name, name, noop_hotkey, NULL);
	assert_int_not_equal(id, OBS_INVALID_HOTKEY_ID);
	return id;
}

struct count_data {
	obs_hotkey_id id;
	size_t count;
};

static bool count_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct count_data *count = data;
	if (obs_hotkey_binding_get_hotkey_id(binding) == count->id)
		count->count++;
	return true;
}

static size_t binding_count(obs_hotkey_id id)
{
	struct count_data count = {id, 0};
	obs_enum_hotkey_bindings(count_binding, &count);
	return count.count;
}

/* The i-th distinct combination: a letter and a set of modifiers. */
static obs_key_combination_t distinct_combo(size_t i)
{
	obs_key_combination_t combo = {0, (obs_key_t)(OBS_KEY_A + (int)(i % 26))};
	size_t mask = i / 26;
	const uint32_t flags[] = {INTERACT_SHIFT_KEY, INTERACT_CONTROL_KEY, INTERACT_ALT_KEY, INTERACT_COMMAND_KEY};
	for (size_t bit = 0; bit < 4; bit++)
		if (mask & ((size_t)1 << bit))
			combo.modifiers |= flags[bit];
	return combo;
}

struct order_data {
	obs_hotkey_id ids[16];
	obs_key_combination_t combos[16];
	size_t count;
};

static bool record_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct order_data *order = data;
	if (order->count < 16) {
		order->ids[order->count] = obs_hotkey_binding_get_hotkey_id(binding);
		order->combos[order->count] = obs_hotkey_binding_get_key_combination(binding);
	}
	order->count++;
	return true;
}

/* Removing one hotkey's bindings, interleaved with others', leaves the others
 * in their order. */
static void removal_keeps_other_bindings_in_order(void **state)
{
	(void)state;
	obs_hotkey_id a = register_hotkey("removal.order.a");
	obs_hotkey_id b = register_hotkey("removal.order.b");
	obs_hotkey_id c = register_hotkey("removal.order.c");

	obs_key_combination_t a_combos[] = {distinct_combo(0), distinct_combo(1)};
	obs_key_combination_t b_combos[] = {distinct_combo(2), distinct_combo(3), distinct_combo(4)};
	obs_key_combination_t c_combos[] = {distinct_combo(5)};
	obs_hotkey_load_bindings(a, a_combos, 2);
	obs_hotkey_load_bindings(b, b_combos, 3);
	obs_hotkey_load_bindings(c, c_combos, 1);
	/* Reload a: its bindings go, then come back after c's. */
	obs_hotkey_load_bindings(a, a_combos, 2);

	obs_hotkey_unregister(b);

	struct order_data order = {0};
	obs_enum_hotkey_bindings(record_binding, &order);
	assert_int_equal(order.count, 3);
	assert_true(order.ids[0] == c);
	assert_int_equal(order.combos[0].key, c_combos[0].key);
	assert_true(order.ids[1] == a);
	assert_int_equal(order.combos[1].key, a_combos[0].key);
	assert_true(order.ids[2] == a);
	assert_int_equal(order.combos[2].key, a_combos[1].key);

	obs_hotkey_unregister(a);
	obs_hotkey_unregister(c);
	assert_int_equal(binding_count(a) + binding_count(c), 0);
}

/* A release callback that reloads another hotkey's bindings while A's
 * bindings are being removed. The other hotkey's bindings sit before A's, so
 * the reload moves A's binding down and appends the new ones after it: an
 * index found before the release then names one of the new bindings. */
static obs_key_combination_t other_combos[OTHER_BINDINGS];

struct reentrant_data {
	obs_hotkey_id a;
	obs_hotkey_id other;
	obs_key_combination_t a_combo;
	size_t loads;
};

static void reload_other_on_release(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)id;
	(void)hotkey;
	struct reentrant_data *reentrant = data;
	if (pressed || reentrant->loads)
		return;

	reentrant->loads++;
	obs_hotkey_load_bindings(reentrant->other, other_combos, OTHER_BINDINGS);
}

/* Holds the hotkey mutex, so the hotkey thread (which releases a binding
 * whose key is not held) cannot release A's binding before the removal does. */
static void press_then_remove(void *data)
{
	struct reentrant_data *reentrant = data;
	obs_hotkey_inject_event(reentrant->a_combo, true);
	obs_hotkey_load_bindings(reentrant->a, NULL, 0);
}

static void removal_keeps_bindings_a_release_adds(void **state)
{
	(void)state;
	for (size_t i = 0; i < OTHER_BINDINGS; i++)
		other_combos[i] = distinct_combo(100 + i);

	struct reentrant_data reentrant = {0};
	reentrant.other = register_hotkey("removal.reentrant.other");
	reentrant.a = obs_hotkey_register_frontend("removal.reentrant.a", "removal.reentrant.a",
						   reload_other_on_release, &reentrant);
	assert_int_not_equal(reentrant.a, OBS_INVALID_HOTKEY_ID);
	reentrant.a_combo = distinct_combo(7);

	obs_hotkey_load_bindings(reentrant.other, other_combos, OTHER_BINDINGS);
	obs_hotkey_load_bindings(reentrant.a, &reentrant.a_combo, 1);

	obs_hotkey_update_atomic(press_then_remove, &reentrant);

	assert_int_equal(reentrant.loads, 1);
	assert_int_equal(binding_count(reentrant.a), 0);
	assert_int_equal(binding_count(reentrant.other), OTHER_BINDINGS);

	obs_hotkey_unregister(reentrant.a);
	obs_hotkey_unregister(reentrant.other);
	assert_int_equal(binding_count(reentrant.other), 0);
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL)) {
		puts("obs_startup failed, skipping");
		return 0;
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(removal_keeps_other_bindings_in_order),
		cmocka_unit_test(removal_keeps_bindings_a_release_adds),
	};
	int rc = cmocka_run_group_tests(tests, NULL, NULL);

	obs_shutdown();
	return rc;
}
