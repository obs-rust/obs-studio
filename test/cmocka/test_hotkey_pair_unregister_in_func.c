/* A hotkey pair whose func unregisters its own pair (#6517).
 *
 * libobs registers each half of a hotkey pair with a callback that calls the
 * half's func and, when the func returns true, writes the half's latch
 * (pressed0 or pressed1) into the pair. A func can unregister its own pair:
 * directly, as here, or by dropping the last reference to the source,
 * output, encoder or service that owns the pair. The callback then wrote the
 * latch into the freed pair (a one-byte use-after-free write; ASan reports
 * it as heap-use-after-free).
 *
 * Without ASan the write is made visible by registering a second pair inside
 * the func, right after the unregister: the allocator hands it the block the
 * first pair just freed (glibc's per-size cache is last in, first out), so
 * the stray write latches a half of the new pair that was never pressed, and
 * the new pair's other half then drops its events. The checks hold whatever
 * the allocator does; only the RED depends on the reuse.
 *
 * Like test_hotkey_pair_latch, it drives the halves through
 * obs_hotkey_trigger_routed_callback() with callback rerouting on (the
 * frontend's router and obs-websocket's TriggerHotkeyByName), which runs a
 * half's callback on the calling thread with the hotkey mutex held. It links
 * the real libobs and uses only the public API, so it covers the C reference
 * and the hybrid libobs alike. Run under xvfb-run on Linux: obs_startup
 * needs a display there. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include <obs.h>

/* The pair the func unregisters, and the pair it registers after. */
static obs_hotkey_pair_id doomed = OBS_INVALID_HOTKEY_PAIR_ID;
static obs_hotkey_pair_id fresh = OBS_INVALID_HOTKEY_PAIR_ID;

/* Calls of the fresh pair's funcs, per half. */
static int fresh_calls[2];

static bool fresh_func(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)id;
	(void)hotkey;
	fresh_calls[(int)(intptr_t)data]++;
	return pressed;
}

/* On a press: unregister this func's own pair, register the fresh pair, and
 * report that the press was acted on (true), as the frontend's funcs do. */
static bool doomed_func(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)hotkey;
	if (!pressed)
		return false;

	assert_true(id == doomed);
	obs_hotkey_pair_unregister(id);
	fresh = obs_hotkey_pair_register_frontend("test.unreg.fresh.first", "fresh first", "test.unreg.fresh.second",
						  "fresh second", fresh_func, fresh_func, (void *)(intptr_t)0,
						  (void *)(intptr_t)1);
	return true;
}

static bool find_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	struct {
		const char *name;
		obs_hotkey_id id;
	} *find = data;
	if (strcmp(obs_hotkey_get_name(key), find->name) != 0)
		return true;
	find->id = id;
	return false;
}

static obs_hotkey_id hotkey_named(const char *name)
{
	struct {
		const char *name;
		obs_hotkey_id id;
	} find = {name, OBS_INVALID_HOTKEY_ID};
	obs_enum_hotkeys(find_hotkey, &find);
	return find.id;
}

static int setup(void **state)
{
	(void)state;
	fresh = OBS_INVALID_HOTKEY_PAIR_ID;
	fresh_calls[0] = fresh_calls[1] = 0;
	doomed = obs_hotkey_pair_register_frontend("test.unreg.doomed.first", "doomed first",
						   "test.unreg.doomed.second", "doomed second", doomed_func,
						   doomed_func, NULL, NULL);
	assert_int_not_equal(doomed, OBS_INVALID_HOTKEY_PAIR_ID);
	obs_hotkey_enable_callback_rerouting(true);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	obs_hotkey_enable_callback_rerouting(false);
	obs_hotkey_pair_unregister(doomed);
	obs_hotkey_pair_unregister(fresh);
	doomed = fresh = OBS_INVALID_HOTKEY_PAIR_ID;
	return 0;
}

/* Press the doomed pair's half `half`; its func unregisters the pair. Then
 * the pair's hotkeys are gone, and the fresh pair's two halves both work:
 * neither is latched by the doomed pair's press. */
static void press_unregisters_own_pair(int half)
{
	obs_hotkey_id doomed_half = hotkey_named(half ? "test.unreg.doomed.second" : "test.unreg.doomed.first");
	assert_int_not_equal(doomed_half, OBS_INVALID_HOTKEY_ID);

	obs_hotkey_trigger_routed_callback(doomed_half, true);

	assert_int_not_equal(fresh, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_true(hotkey_named("test.unreg.doomed.first") == OBS_INVALID_HOTKEY_ID);
	assert_true(hotkey_named("test.unreg.doomed.second") == OBS_INVALID_HOTKEY_ID);

	/* The doomed pair's release finds no hotkey and does nothing. */
	obs_hotkey_trigger_routed_callback(doomed_half, false);

	/* The fresh pair's half on the other side from the press first: a
	 * latch the press left on the same side would drop it. */
	obs_hotkey_id fresh_other = hotkey_named(half ? "test.unreg.fresh.first" : "test.unreg.fresh.second");
	obs_hotkey_id fresh_same = hotkey_named(half ? "test.unreg.fresh.second" : "test.unreg.fresh.first");
	int other = half ? 0 : 1;

	obs_hotkey_trigger_routed_callback(fresh_other, true);
	if (fresh_calls[other] != 1)
		fprintf(stderr, "fresh pair half %d: %d calls after its press, expected 1\n", other,
			fresh_calls[other]);
	assert_int_equal(fresh_calls[other], 1);
	obs_hotkey_trigger_routed_callback(fresh_other, false);

	obs_hotkey_trigger_routed_callback(fresh_same, true);
	assert_int_equal(fresh_calls[half], 1);
	obs_hotkey_trigger_routed_callback(fresh_same, false);
}

static void first_func_unregisters_own_pair(void **state)
{
	(void)state;
	press_unregisters_own_pair(0);
}

static void second_func_unregisters_own_pair(void **state)
{
	(void)state;
	press_unregisters_own_pair(1);
}

int main(void)
{
	if (!obs_startup("en-US", NULL, NULL)) {
		puts("obs_startup failed, skipping");
		return 0;
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(first_func_unregisters_own_pair, setup, teardown),
		cmocka_unit_test_setup_teardown(second_func_unregisters_own_pair, setup, teardown),
	};
	int rc = cmocka_run_group_tests(tests, NULL, NULL);
	obs_shutdown();
	return rc;
}
