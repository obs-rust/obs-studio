/* Characterizes the item state that follows an item into another scene
 * (#7287): move_active_child() and obs_sceneitem_move_hotkeys(), which
 * obs_sceneitem_group_add_item(), obs_sceneitem_group_remove_item(),
 * obs_scene_insert_group() and obs_scene_reorder_items2() run, on real
 * scenes of a started libobs (no graphics):
 *
 *   - a visible item's source keeps its show and activate counts when the
 *     item moves into a group and out again, on a scene that is both active
 *     (main view) and showing (an extra show): the group's scene takes it as
 *     an active child, with one main view and one extra show, before the old
 *     scene lets it go; the counts reach 0 when the scene stops;
 *   - a hidden item's source moves without gaining a count, and is counted
 *     through the group once it is shown there;
 *   - obs_scene_insert_group() moves the counts of the visible items it
 *     groups and leaves the hidden ones at 0;
 *   - an item that obs_scene_reorder_items2() lists in the group it is
 *     already in keeps its counts;
 *   - obs_scene_reorder_items2() registers the item's show and hide hotkeys
 *     again under the scene it moves into, described from the translations
 *     current at the move, and both bindings come along; the old pair is
 *     gone.
 *
 * test_scene_reorder_items2 and test_group_active_refs cover the show
 * counts of single moves; test_sceneitem_init_hotkeys the registration.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_move_item_state_input"
#define SKIP 77

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "move item state input";
}

static void *data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void data_destroy(void *data)
{
	(void)data;
}

static uint32_t input_width(void *data)
{
	(void)data;
	return 64;
}

static uint32_t input_height(void *data)
{
	(void)data;
	return 48;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

/* The source's show and activate counts. */
static void assert_counts(obs_source_t *source, long show, long activate)
{
	long s = os_atomic_load_long(&source->show_refs);
	long a = os_atomic_load_long(&source->activate_refs);
	if (s != show || a != activate) {
		fprintf(stderr, "%s: show %ld activate %ld, expected %ld %ld\n", obs_source_get_name(source), s, a,
			show, activate);
		fail();
	}
}

/* The scene active on the main view once and shown once more: two shows,
 * one of them an activation. */
static void start_scene(obs_scene_t *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_inc_active(source);
	obs_source_inc_showing(source);
	assert_counts(source, 2, 1);
}

static void stop_scene(obs_scene_t *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_dec_showing(source);
	obs_source_dec_active(source);
	assert_counts(source, 0, 0);
}

/* Into a group and out again: the source keeps both counts, as does the
 * group's own source; everything ends at 0. */
static void visible_item_keeps_its_counts(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("move-state-visible");
	assert_non_null(scene);
	obs_source_t *input = new_input("move-state-visible-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "move-state-visible-g");
	assert_non_null(item);
	assert_non_null(group);
	obs_source_t *group_source = obs_sceneitem_get_source(group);

	start_scene(scene);
	assert_counts(input, 2, 1);
	assert_counts(group_source, 2, 1);

	obs_sceneitem_group_add_item(group, item);
	assert_ptr_equal(obs_sceneitem_get_scene(item), obs_sceneitem_group_get_scene(group));
	assert_counts(input, 2, 1);
	assert_counts(group_source, 2, 1);

	obs_sceneitem_group_remove_item(group, item);
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);
	assert_counts(input, 2, 1);

	stop_scene(scene);
	assert_counts(input, 0, 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* A hidden item moves with no count, and the group counts it once it is
 * shown there; it leaves the group's tree when it goes back out. */
static void hidden_item_moves_without_counts(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("move-state-hidden");
	assert_non_null(scene);
	obs_source_t *input = new_input("move-state-hidden-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "move-state-hidden-g");
	assert_non_null(item);
	assert_non_null(group);
	obs_sceneitem_set_visible(item, false);

	start_scene(scene);
	assert_counts(input, 0, 0);

	obs_sceneitem_group_add_item(group, item);
	assert_counts(input, 0, 0);

	obs_sceneitem_set_visible(item, true);
	assert_counts(input, 2, 1);
	obs_sceneitem_set_visible(item, false);
	assert_counts(input, 0, 0);

	obs_sceneitem_group_remove_item(group, item);
	assert_counts(input, 0, 0);
	obs_sceneitem_set_visible(item, true);
	assert_counts(input, 2, 1);

	stop_scene(scene);
	assert_counts(input, 0, 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* obs_scene_insert_group() moves a visible item's counts into the new
 * group and leaves a hidden one's at 0. */
static void insert_group_moves_the_counts(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("move-state-insert");
	assert_non_null(scene);
	obs_source_t *shown = new_input("move-state-insert-shown");
	obs_source_t *hidden = new_input("move-state-insert-hidden");
	obs_sceneitem_t *s = obs_scene_add(scene, shown);
	obs_sceneitem_t *h = obs_scene_add(scene, hidden);
	assert_non_null(s);
	assert_non_null(h);
	obs_sceneitem_set_visible(h, false);

	start_scene(scene);
	assert_counts(shown, 2, 1);
	assert_counts(hidden, 0, 0);

	obs_sceneitem_t *items[] = {s, h};
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "move-state-insert-g", items, 2);
	assert_non_null(group);
	assert_ptr_equal(obs_sceneitem_get_scene(s), obs_sceneitem_group_get_scene(group));
	assert_ptr_equal(obs_sceneitem_get_scene(h), obs_sceneitem_group_get_scene(group));
	assert_counts(obs_sceneitem_get_source(group), 2, 1);
	assert_counts(shown, 2, 1);
	assert_counts(hidden, 0, 0);

	stop_scene(scene);
	assert_counts(shown, 0, 0);
	assert_counts(hidden, 0, 0);

	obs_source_release(hidden);
	obs_source_release(shown);
	obs_scene_release(scene);
	drain();
}

/* An item listed in the group it is already in stays where it is, with its
 * counts. */
static void reorder_within_a_group_keeps_counts(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("move-state-same");
	assert_non_null(scene);
	obs_source_t *input = new_input("move-state-same-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_t *other = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "move-state-same-g");
	assert_non_null(item);
	assert_non_null(other);
	assert_non_null(group);
	obs_sceneitem_group_add_item(group, item);

	start_scene(scene);
	/* Two visible items of the same input: two of each count per item. */
	assert_counts(input, 4, 2);

	/* The group first now; the item is listed in its group again. */
	struct obs_sceneitem_order_info order[] = {{NULL, group}, {group, item}, {NULL, other}};
	assert_true(obs_scene_reorder_items2(scene, order, 3));
	assert_ptr_equal(obs_sceneitem_get_scene(item), obs_sceneitem_group_get_scene(group));
	assert_counts(input, 4, 2);

	stop_scene(scene);
	assert_counts(input, 0, 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* The item's show or hide hotkey, found by name. */
struct find_key {
	const char *name;
	obs_source_t *owner;
	obs_source_t *other;
	int by_other;
	obs_hotkey_id id;
	obs_hotkey_id partner;
	const char *description;
	int found;
};

static bool find_key(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	struct find_key *f = data;
	if (strcmp(obs_hotkey_get_name(key), f->name) != 0 ||
	    obs_hotkey_get_registerer_type(key) != OBS_HOTKEY_REGISTERER_SOURCE)
		return true;
	/* Items of other scenes have the same ids: only this case's two
	 * owners count. */
	obs_weak_source_t *registerer = obs_hotkey_get_registerer(key);
	if (obs_weak_source_references_source(registerer, f->other)) {
		f->by_other++;
		return true;
	}
	if (!obs_weak_source_references_source(registerer, f->owner))
		return true;
	f->id = id;
	f->partner = obs_hotkey_get_pair_partner_id(key);
	f->description = obs_hotkey_get_description(key);
	f->found++;
	return true;
}

/* The item's hotkey of side `show` exists once, registered by `owner` and
 * not by `other`, described as `description`. */
static obs_hotkey_id assert_key(obs_sceneitem_t *item, bool show, obs_source_t *owner, obs_source_t *other,
				const char *description, obs_hotkey_id *partner)
{
	char name[64];
	snprintf(name, sizeof(name), "libobs.%s_scene_item.%" PRIi64, show ? "show" : "hide",
		 obs_sceneitem_get_id(item));
	struct find_key f = {.name = name, .owner = owner, .other = other};
	obs_enum_hotkeys(find_key, &f);
	assert_int_equal(f.found, 1);
	assert_int_equal(f.by_other, 0);
	assert_string_equal(f.description, description);
	*partner = f.partner;
	return f.id;
}

struct find_binding {
	obs_hotkey_id id;
	obs_key_combination_t combo;
	int found;
};

static bool find_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct find_binding *f = data;
	if (obs_hotkey_binding_get_hotkey_id(binding) == f->id) {
		f->combo = obs_hotkey_binding_get_key_combination(binding);
		f->found++;
	}
	return true;
}

static int bindings_of(obs_hotkey_id id, obs_key_t *key)
{
	struct find_binding f = {id, {0}, 0};
	obs_enum_hotkey_bindings(find_binding, &f);
	if (key)
		*key = f.combo.key;
	return f.found;
}

static void assert_bound(obs_hotkey_id id, obs_key_t key)
{
	obs_key_t bound = OBS_KEY_NONE;
	assert_int_equal(bindings_of(id, &bound), 1);
	assert_int_equal(bound, key);
}

/* Into a group and out: both sides registered again by the scene the item
 * moves into, with the translations of that moment and both bindings; the
 * old pair and its bindings are gone. */
static void hotkeys_follow_the_item(void **state)
{
	(void)state;
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	obs_scene_t *scene = obs_scene_create("move-state-keys");
	assert_non_null(scene);
	obs_source_t *input = new_input("move-state-keys-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "move-state-keys-g");
	assert_non_null(item);
	assert_non_null(group);
	obs_source_t *scene_source = obs_scene_get_source(scene);
	obs_source_t *group_source = obs_sceneitem_get_source(group);

	obs_hotkey_id partner;
	obs_hotkey_id show = assert_key(item, true, scene_source, group_source, "Show move-state-keys-input", &partner);
	obs_hotkey_id hide =
		assert_key(item, false, scene_source, group_source, "Hide move-state-keys-input", &partner);
	assert_int_equal(partner, show);
	obs_key_combination_t show_combo = {0, OBS_KEY_F7};
	obs_key_combination_t hide_combo = {0, OBS_KEY_F8};
	obs_hotkey_load_bindings(show, &show_combo, 1);
	obs_hotkey_load_bindings(hide, &hide_combo, 1);

	obs_hotkeys_set_sceneitem_hotkeys_translations("In %1", "Out %1");
	struct obs_sceneitem_order_info into[] = {{NULL, group}, {group, item}};
	assert_true(obs_scene_reorder_items2(scene, into, 2));
	assert_ptr_equal(obs_sceneitem_get_scene(item), obs_sceneitem_group_get_scene(group));

	obs_hotkey_id new_show =
		assert_key(item, true, group_source, scene_source, "In move-state-keys-input", &partner);
	obs_hotkey_id new_hide =
		assert_key(item, false, group_source, scene_source, "Out move-state-keys-input", &partner);
	assert_int_equal(partner, new_show);
	assert_int_not_equal(new_show, show);
	assert_int_not_equal(new_hide, hide);
	assert_bound(new_show, OBS_KEY_F7);
	assert_bound(new_hide, OBS_KEY_F8);
	assert_int_equal(bindings_of(show, NULL), 0);
	assert_int_equal(bindings_of(hide, NULL), 0);

	obs_hotkeys_set_sceneitem_hotkeys_translations("Back %1", "Away %1");
	struct obs_sceneitem_order_info out[] = {{NULL, item}, {NULL, group}};
	assert_true(obs_scene_reorder_items2(scene, out, 2));
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);

	show = assert_key(item, true, scene_source, group_source, "Back move-state-keys-input", &partner);
	hide = assert_key(item, false, scene_source, group_source, "Away move-state-keys-input", &partner);
	assert_int_equal(partner, show);
	assert_bound(show, OBS_KEY_F7);
	assert_bound(hide, OBS_KEY_F8);
	assert_int_equal(bindings_of(new_show, NULL), 0);
	assert_int_equal(bindings_of(new_hide, NULL), 0);

	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
		.get_width = input_width,
		.get_height = input_height,
	};
	obs_register_source(&input);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	drain();
	obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(visible_item_keeps_its_counts), cmocka_unit_test(hidden_item_moves_without_counts),
		cmocka_unit_test(insert_group_moves_the_counts), cmocka_unit_test(reorder_within_a_group_keeps_counts),
		cmocka_unit_test(hotkeys_follow_the_item),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
