#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include <obs.h>
#include <obs-hotkey.h>

/* init_hotkeys() of libobs/obs-sceneitem-init-hotkeys.c.h (#7219): the
 * visibility hotkey pair obs_scene_add() registers for an item of a public
 * scene, through the public API only. The pair is named after the item's
 * id, registered on the scene's source with the current translations (every
 * "%1" replaced by the source's name, an empty template giving no
 * description), and a binding saved under the legacy name-based keys of the
 * scene source's hotkey data is copied to the id-based keys before the
 * registration loads them. A private scene's item gets no pair. */

struct key_lookup {
	const char *name;
	obs_hotkey_id id;
	obs_hotkey_id partner;
	const char *description;
	obs_hotkey_registerer_t registerer_type;
	void *registerer;
	unsigned count;
};

static bool find_key(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	struct key_lookup *lookup = data;
	if (strcmp(obs_hotkey_get_name(key), lookup->name) == 0) {
		lookup->id = id;
		lookup->partner = obs_hotkey_get_pair_partner_id(key);
		lookup->description = obs_hotkey_get_description(key);
		lookup->registerer_type = obs_hotkey_get_registerer_type(key);
		lookup->registerer = obs_hotkey_get_registerer(key);
		lookup->count++;
	}
	return true;
}

static void key_name(char *name, size_t size, int64_t id, bool show)
{
	snprintf(name, size, "libobs.%s_scene_item.%lld", show ? "show" : "hide", (long long)id);
}

/* The hotkey of the item's show or hide side, which must exist once. */
static struct key_lookup lookup_key(obs_sceneitem_t *item, bool show, char *name, size_t size)
{
	key_name(name, size, obs_sceneitem_get_id(item), show);
	struct key_lookup lookup = {name, OBS_INVALID_HOTKEY_ID, OBS_INVALID_HOTKEY_ID, NULL, 0, NULL, 0};
	obs_enum_hotkeys(find_key, &lookup);
	assert_int_equal(lookup.count, 1);
	return lookup;
}

static unsigned count_keys(int64_t id, bool show)
{
	char name[96];
	key_name(name, sizeof(name), id, show);
	struct key_lookup lookup = {name, OBS_INVALID_HOTKEY_ID, OBS_INVALID_HOTKEY_ID, NULL, 0, NULL, 0};
	obs_enum_hotkeys(find_key, &lookup);
	return lookup.count;
}

static void assert_description(const char *actual, const char *expected)
{
	if (expected)
		assert_string_equal(actual, expected);
	else
		/* An empty template leaves the dstr NULL. */
		assert_null(actual);
}

struct binding_lookup {
	obs_hotkey_id id;
	obs_key_t keys[4];
	unsigned count;
};

static bool find_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct binding_lookup *lookup = data;
	if (obs_hotkey_binding_get_hotkey_id(binding) == lookup->id) {
		if (lookup->count < 4)
			lookup->keys[lookup->count] = obs_hotkey_binding_get_key_combination(binding).key;
		lookup->count++;
	}
	return true;
}

/* The single key bound to `id`, or OBS_KEY_NONE when nothing is bound. */
static obs_key_t bound_key(obs_hotkey_id id)
{
	struct binding_lookup lookup = {id, {OBS_KEY_NONE}, 0};
	obs_enum_hotkey_bindings(find_binding, &lookup);
	assert_true(lookup.count <= 1);
	return lookup.count ? lookup.keys[0] : OBS_KEY_NONE;
}

static obs_data_array_t *binding_array(const char *key)
{
	obs_data_array_t *array = obs_data_array_create();
	obs_data_t *binding = obs_data_create();
	obs_data_set_string(binding, "key", key);
	obs_data_array_push_back(array, binding);
	obs_data_release(binding);
	return array;
}

static void set_binding(obs_data_t *data, const char *name, const char *key)
{
	obs_data_array_t *array = binding_array(key);
	obs_data_set_array(data, name, array);
	obs_data_array_release(array);
}

static void destroy_scene(obs_scene_t *scene)
{
	obs_source_remove(obs_scene_get_source(scene));
	obs_scene_release(scene);
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* Each item gets one show and one hide hotkey named after its id, a pair
 * registered on the scene's source, described from the current
 * translations with the source's name. */
static void pair_named_after_the_item_id(void **state)
{
	(void)state;
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	obs_scene_t *scene = obs_scene_create("init-parent");
	obs_scene_t *child = obs_scene_create("init-child");
	assert_non_null(scene);
	assert_non_null(child);
	obs_source_t *source = obs_scene_get_source(child);

	obs_sceneitem_t *first = obs_scene_add(scene, source);
	obs_sceneitem_t *second = obs_scene_add(scene, source);
	assert_non_null(first);
	assert_non_null(second);
	assert_int_not_equal(obs_sceneitem_get_id(first), obs_sceneitem_get_id(second));

	obs_sceneitem_t *items[] = {first, second};
	for (size_t i = 0; i < 2; i++) {
		char show_name[96], hide_name[96];
		struct key_lookup show = lookup_key(items[i], true, show_name, sizeof(show_name));
		struct key_lookup hide = lookup_key(items[i], false, hide_name, sizeof(hide_name));
		assert_description(show.description, "Show init-child");
		assert_description(hide.description, "Hide init-child");
		/* One pair: each side is the other's partner. */
		assert_int_equal(show.partner, hide.id);
		assert_int_equal(hide.partner, show.id);
		assert_int_equal(show.registerer_type, OBS_HOTKEY_REGISTERER_SOURCE);
		assert_int_equal(hide.registerer_type, OBS_HOTKEY_REGISTERER_SOURCE);
		obs_source_t *registerer = obs_weak_source_get_source(show.registerer);
		assert_ptr_equal(registerer, obs_scene_get_source(scene));
		obs_source_release(registerer);
		/* No legacy binding: nothing is bound. */
		assert_int_equal(bound_key(show.id), OBS_KEY_NONE);
		assert_int_equal(bound_key(hide.id), OBS_KEY_NONE);
	}

	destroy_scene(scene);
	destroy_scene(child);
	drain();
}

/* Every "%1" of the templates is replaced by the source's name, once per
 * occurrence; an empty template gives no description. */
static void descriptions_from_the_templates(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("templates-parent");
	obs_scene_t *child = obs_scene_create("a%1b");
	assert_non_null(scene);
	assert_non_null(child);
	obs_source_t *source = obs_scene_get_source(child);

	obs_hotkeys_set_sceneitem_hotkeys_translations("[%1] show %1", "%1%1");
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	char show_name[96], hide_name[96];
	assert_description(lookup_key(item, true, show_name, sizeof(show_name)).description, "[a%1b] show a%1b");
	assert_description(lookup_key(item, false, hide_name, sizeof(hide_name)).description, "a%1ba%1b");

	obs_hotkeys_set_sceneitem_hotkeys_translations("no placeholder", "");
	item = obs_scene_add(scene, source);
	assert_non_null(item);
	assert_description(lookup_key(item, true, show_name, sizeof(show_name)).description, "no placeholder");
	assert_description(lookup_key(item, false, hide_name, sizeof(hide_name)).description, NULL);

	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	destroy_scene(scene);
	destroy_scene(child);
	drain();
}

/* A binding saved under the legacy name-based key of the scene source's
 * hotkey data is copied to the id-based key, replacing what that held, and
 * loaded by the registration; each side on its own. */
static void legacy_bindings_migrate(void **state)
{
	(void)state;
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	obs_scene_t *child = obs_scene_create("legacy-child");
	obs_scene_t *other = obs_scene_create("legacy-other");
	assert_non_null(child);
	assert_non_null(other);

	obs_data_t *hotkeys = obs_data_create();
	set_binding(hotkeys, "libobs.show_scene_item.legacy-child", "OBS_KEY_A");
	set_binding(hotkeys, "libobs.hide_scene_item.legacy-child", "OBS_KEY_B");
	/* Replaced by the legacy show binding. */
	set_binding(hotkeys, "libobs.show_scene_item.1", "OBS_KEY_C");
	/* Only the hide side of the other source has a legacy binding. */
	set_binding(hotkeys, "libobs.hide_scene_item.legacy-other", "OBS_KEY_D");
	obs_source_t *parent = obs_source_create("scene", "legacy-parent", NULL, hotkeys);
	obs_data_release(hotkeys);
	assert_non_null(parent);
	obs_scene_t *scene = obs_scene_from_source(parent);
	assert_non_null(scene);

	obs_sceneitem_t *item = obs_scene_add(scene, obs_scene_get_source(child));
	assert_non_null(item);
	assert_int_equal(obs_sceneitem_get_id(item), 1);
	char show_name[96], hide_name[96];
	struct key_lookup show = lookup_key(item, true, show_name, sizeof(show_name));
	struct key_lookup hide = lookup_key(item, false, hide_name, sizeof(hide_name));
	assert_int_equal(bound_key(show.id), OBS_KEY_A);
	assert_int_equal(bound_key(hide.id), OBS_KEY_B);

	obs_sceneitem_t *second = obs_scene_add(scene, obs_scene_get_source(other));
	assert_non_null(second);
	show = lookup_key(second, true, show_name, sizeof(show_name));
	hide = lookup_key(second, false, hide_name, sizeof(hide_name));
	assert_int_equal(bound_key(show.id), OBS_KEY_NONE);
	assert_int_equal(bound_key(hide.id), OBS_KEY_D);

	/* The migrated bindings are what the scene saves under the id keys. */
	obs_data_t *saved = obs_hotkeys_save_source(parent);
	assert_non_null(saved);
	char name[96];
	key_name(name, sizeof(name), obs_sceneitem_get_id(item), true);
	obs_data_array_t *array = obs_data_get_array(saved, name);
	assert_non_null(array);
	assert_int_equal(obs_data_array_count(array), 1);
	obs_data_t *binding = obs_data_array_item(array, 0);
	assert_string_equal(obs_data_get_string(binding, "key"), "OBS_KEY_A");
	obs_data_release(binding);
	obs_data_array_release(array);
	obs_data_release(saved);

	destroy_scene(scene);
	destroy_scene(child);
	destroy_scene(other);
	drain();
}

/* A private scene's items get no pair, a public scene's do. */
static void private_scene_gets_no_pair(void **state)
{
	(void)state;
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	obs_scene_t *hidden = obs_scene_create_private("private-parent");
	obs_scene_t *child = obs_scene_create("private-child");
	assert_non_null(hidden);
	assert_non_null(child);

	unsigned before_show = count_keys(1, true);
	unsigned before_hide = count_keys(1, false);
	obs_sceneitem_t *item = obs_scene_add(hidden, obs_scene_get_source(child));
	assert_non_null(item);
	assert_int_equal(obs_sceneitem_get_id(item), 1);
	assert_int_equal(count_keys(1, true), before_show);
	assert_int_equal(count_keys(1, false), before_hide);

	obs_scene_release(hidden);
	destroy_scene(child);
	drain();
}

static int setup(void **state)
{
	(void)state;
	assert_true(obs_startup("en-US", NULL, NULL));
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
		cmocka_unit_test(pair_named_after_the_item_id),
		cmocka_unit_test(descriptions_from_the_templates),
		cmocka_unit_test(legacy_bindings_migrate),
		cmocka_unit_test(private_scene_gets_no_pair),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
