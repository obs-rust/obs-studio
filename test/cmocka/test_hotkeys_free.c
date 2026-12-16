/* Public-API characterization before extracting obs_hotkeys_free (#6973).
 * obs_shutdown frees the hotkey registry: every hotkey (its name and
 * description), every pair, the bindings array and every key translation.
 * Nothing in the registry outlives the core, so after obs_shutdown the
 * allocation count is back where it was before obs_startup, and the free
 * itself emits no hotkey_unregister.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <obs.h>

static size_t unregistered;

static void on_unregister(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	unregistered++;
}

static void hotkey_func(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
}

static bool pair_func(void *data, obs_hotkey_pair_id id, obs_hotkey_t *hotkey, bool pressed)
{
	(void)data;
	(void)id;
	(void)hotkey;
	(void)pressed;
	return true;
}

static void start(void)
{
	assert_true(obs_startup("en-US", NULL, NULL));
	obs_hotkey_enable_background_press(false);
	unregistered = 0;
	signal_handler_connect(obs_get_signal_handler(), "hotkey_unregister", on_unregister, NULL);
}

static size_t count_hotkeys_cb_total;

static bool count_hotkeys_cb(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)data;
	(void)id;
	(void)key;
	count_hotkeys_cb_total++;
	return true;
}

static size_t count_hotkeys(void)
{
	count_hotkeys_cb_total = 0;
	obs_enum_hotkeys(count_hotkeys_cb, NULL);
	return count_hotkeys_cb_total;
}

static size_t count_bindings_total;

static bool count_bindings_cb(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)data;
	(void)idx;
	(void)binding;
	count_bindings_total++;
	return true;
}

static size_t count_bindings(void)
{
	count_bindings_total = 0;
	obs_enum_hotkey_bindings(count_bindings_cb, NULL);
	return count_bindings_total;
}

static void load_bindings(obs_hotkey_id id, const char *json)
{
	obs_data_t *data = obs_data_create_from_json(json);
	assert_non_null(data);
	obs_data_array_t *bindings = obs_data_get_array(data, "bindings");
	assert_non_null(bindings);
	obs_hotkey_load(id, bindings);
	obs_data_array_release(bindings);
	obs_data_release(data);
}

/* An empty registry: shutdown leaves no allocation behind. */
static void empty_registry(void **state)
{
	(void)state;
	long before = bnum_allocs();
	start();
	assert_int_equal(count_hotkeys(), 0);
	obs_shutdown();
	assert_int_equal(unregistered, 0);
	assert_int_equal(bnum_allocs(), before);
}

/* Hotkeys, a pair, their bindings and key translations alive at shutdown
 * are all freed, without a hotkey_unregister signal. */
static void populated_registry(void **state)
{
	(void)state;
	long before = bnum_allocs();
	start();

	obs_hotkey_id a = obs_hotkey_register_frontend("free.a", "Free A", hotkey_func, NULL);
	obs_hotkey_id b = obs_hotkey_register_frontend("free.b", "Free B", hotkey_func, NULL);
	obs_hotkey_pair_id pair = obs_hotkey_pair_register_frontend("free.on", "On", "free.off", "Off", pair_func,
								    pair_func, NULL, NULL);
	assert_int_not_equal(a, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(b, OBS_INVALID_HOTKEY_ID);
	assert_int_not_equal(pair, OBS_INVALID_HOTKEY_PAIR_ID);
	assert_int_equal(count_hotkeys(), 4);

	/* Names set after registration replace the registered copies. */
	obs_hotkey_set_name(a, "free.a.renamed");
	obs_hotkey_set_description(b, "Free B renamed");

	load_bindings(a, "{\"bindings\":[{\"key\":\"OBS_KEY_F13\"},{\"key\":\"OBS_KEY_F14\",\"shift\":true}]}");
	load_bindings(b, "{\"bindings\":[{\"key\":\"OBS_KEY_F15\",\"control\":true}]}");
	assert_int_equal(count_bindings(), 3);

	struct obs_hotkeys_translations t = {
		.insert = "Insert key",
		.del = "Delete key",
		.space = "Space bar",
		.numpad_num = "Pad %1",
		.mouse_num = "Button %1",
	};
	obs_hotkeys_set_translations(&t);

	unregistered = 0;
	obs_shutdown();
	assert_int_equal(unregistered, 0);
	assert_int_equal(bnum_allocs(), before);
}

/* A registry emptied before shutdown, then refilled by a second startup,
 * frees the same way: the free leaves no state behind for the next core. */
static void restart(void **state)
{
	(void)state;
	long before = bnum_allocs();
	start();
	obs_hotkey_id id = obs_hotkey_register_frontend("free.gone", "Gone", hotkey_func, NULL);
	load_bindings(id, "{\"bindings\":[{\"key\":\"OBS_KEY_F16\"}]}");
	obs_hotkey_unregister(id);
	assert_int_equal(unregistered, 1);
	assert_int_equal(count_bindings(), 0);
	obs_shutdown();
	assert_int_equal(bnum_allocs(), before);

	start();
	assert_int_equal(count_hotkeys(), 0);
	assert_int_equal(count_bindings(), 0);
	obs_hotkey_register_frontend("free.again", "Again", hotkey_func, NULL);
	assert_int_equal(count_hotkeys(), 1);
	obs_shutdown();
	assert_int_equal(unregistered, 0);
	assert_int_equal(bnum_allocs(), before);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(empty_registry),
		cmocka_unit_test(populated_registry),
		cmocka_unit_test(restart),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
