/* Characterizes obs_sceneitem_save(item, arr) and obs_sceneitems_add(scene,
 * arr), the pair that copies scene items out to an obs_data_array_t and back
 * in (the frontend's scene-item paste), on real scenes of a started libobs
 * (no graphics):
 *
 *   - obs_sceneitem_save() appends the item's settings object to the array,
 *     after what is already there; for a group it first appends each child,
 *     in the group's order, marked "group_item_backup", then the group itself;
 *     a NULL array leaves the item as it was;
 *   - obs_sceneitems_add() loads each element in array order as a new item at
 *     the end of the scene, each announced with one "item_add" on the scene's
 *     source after it is listed; an element whose source is missing and a
 *     group backup element are skipped with no signal; a group's element
 *     brings the group's source back as a group item;
 *   - obs_sceneitems_add() with a NULL array, or a NULL scene with an empty
 *     array or only missing sources, does nothing.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_save_add_input"
#define SKIP 77
#define MAX_ITEMS 8

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "save add input";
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

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* A scene's items, in list order. */
struct list {
	int count;
	obs_sceneitem_t *items[MAX_ITEMS];
};

static bool list_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct list *l = param;
	if (l->count < MAX_ITEMS)
		l->items[l->count] = item;
	l->count++;
	return true;
}

static struct list list_items(obs_scene_t *scene)
{
	struct list l = {0};
	obs_scene_enum_items(scene, list_item, &l);
	return l;
}

/* What each "item_add" handler call saw. */
struct watch {
	obs_scene_t *scene;
	int signals;
	obs_scene_t *scenes[MAX_ITEMS];
	obs_sceneitem_t *items[MAX_ITEMS];
	bool last[MAX_ITEMS];
};

static void on_item_add(void *data, calldata_t *cd)
{
	struct watch *w = data;
	if (w->signals < MAX_ITEMS) {
		obs_sceneitem_t *item = calldata_ptr(cd, "item");
		struct list l = list_items(w->scene);
		w->scenes[w->signals] = calldata_ptr(cd, "scene");
		w->items[w->signals] = item;
		w->last[w->signals] = l.count > 0 && l.count <= MAX_ITEMS && l.items[l.count - 1] == item;
	}
	w->signals++;
}

static void watch_scene(struct watch *w, obs_scene_t *scene)
{
	memset(w, 0, sizeof(*w));
	w->scene = scene;
	signal_handler_connect(obs_source_get_signal_handler(obs_scene_get_source(scene)), "item_add", on_item_add, w);
}

static void unwatch_scene(struct watch *w)
{
	signal_handler_disconnect(obs_source_get_signal_handler(obs_scene_get_source(w->scene)), "item_add",
				  on_item_add, w);
}

/* A public input: obs_sceneitems_add() finds sources by UUID or by name. */
static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create(INPUT_ID, name, NULL, NULL);
	assert_non_null(input);
	return input;
}

static void drop_input(obs_source_t *input)
{
	obs_source_remove(input);
	obs_source_release(input);
}

static const char *entry_name(obs_data_array_t *arr, size_t idx, bool *backup)
{
	obs_data_t *entry = obs_data_array_item(arr, idx);
	assert_non_null(entry);
	const char *name = obs_data_get_string(entry, "name");
	*backup = obs_data_get_bool(entry, "group_item_backup");
	obs_data_release(entry);
	/* The array still holds the entry, so its strings live on. */
	return name;
}

/* One item: one entry with the item's settings, keys included. */
static void save_plain_item(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("save-plain");
	assert_non_null(scene);
	obs_source_t *input = new_input("save-plain-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_set_id(item, 77);
	obs_sceneitem_set_locked(item, true);
	obs_sceneitem_set_visible(item, false);

	obs_data_array_t *arr = obs_data_array_create();
	obs_sceneitem_save(item, arr);
	assert_int_equal(obs_data_array_count(arr), 1);

	obs_data_t *saved = obs_data_array_item(arr, 0);
	assert_string_equal(obs_data_get_string(saved, "name"), "save-plain-input");
	assert_string_equal(obs_data_get_string(saved, "source_uuid"), obs_source_get_uuid(input));
	assert_int_equal(obs_data_get_int(saved, "id"), 77);
	assert_true(obs_data_get_bool(saved, "locked"));
	assert_false(obs_data_get_bool(saved, "visible"));
	assert_false(obs_data_get_bool(saved, "group_item_backup"));
	static const char *const keys[] = {
		"name",
		"source_uuid",
		"visible",
		"locked",
		"rot",
		"scale_ref",
		"align",
		"bounds_type",
		"bounds_align",
		"bounds_crop",
		"crop_left",
		"crop_top",
		"crop_right",
		"crop_bottom",
		"id",
		"pos",
		"scale",
		"bounds",
		"group_item_backup",
		"scale_filter",
		"blend_method",
		"blend_type",
		"show_transition",
		"hide_transition",
		"private_settings",
	};
	for (size_t i = 0; i < sizeof(keys) / sizeof(keys[0]); i++) {
		if (!obs_data_has_user_value(saved, keys[i])) {
			fprintf(stderr, "saved item lacks \"%s\"\n", keys[i]);
			fail();
		}
	}
	obs_data_release(saved);

	/* The item itself is unchanged and stays in its scene. */
	struct list l = list_items(scene);
	assert_int_equal(l.count, 1);
	assert_ptr_equal(l.items[0], item);
	assert_true(obs_sceneitem_locked(item));

	obs_data_array_release(arr);
	obs_scene_release(scene);
	drop_input(input);
	drain();
}

/* Saves append after what the array already holds, in call order. */
static void save_appends_in_order(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("save-order");
	assert_non_null(scene);
	obs_source_t *first_input = new_input("save-order-first");
	obs_source_t *second_input = new_input("save-order-second");
	obs_sceneitem_t *first = obs_scene_add(scene, first_input);
	obs_sceneitem_t *second = obs_scene_add(scene, second_input);
	assert_non_null(first);
	assert_non_null(second);

	obs_data_array_t *arr = obs_data_array_create();
	obs_data_t *existing = obs_data_create();
	obs_data_set_string(existing, "name", "already-there");
	obs_data_array_push_back(arr, existing);
	obs_data_release(existing);

	obs_sceneitem_save(second, arr);
	obs_sceneitem_save(first, arr);
	obs_sceneitem_save(second, arr);
	assert_int_equal(obs_data_array_count(arr), 4);

	bool backup;
	assert_string_equal(entry_name(arr, 0, &backup), "already-there");
	assert_string_equal(entry_name(arr, 1, &backup), "save-order-second");
	assert_false(backup);
	assert_string_equal(entry_name(arr, 2, &backup), "save-order-first");
	assert_false(backup);
	assert_string_equal(entry_name(arr, 3, &backup), "save-order-second");
	assert_false(backup);

	obs_data_array_release(arr);
	obs_scene_release(scene);
	drop_input(second_input);
	drop_input(first_input);
	drain();
}

/* A group: its children first, in the group's order and marked as backups,
 * then the group. */
static void save_group_children_first(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("save-group");
	assert_non_null(scene);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "save-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_source_t *a = new_input("save-group-a");
	obs_source_t *b = new_input("save-group-b");
	assert_non_null(obs_scene_add(inner, a));
	assert_non_null(obs_scene_add(inner, b));

	obs_data_array_t *arr = obs_data_array_create();
	obs_sceneitem_save(group, arr);
	assert_int_equal(obs_data_array_count(arr), 3);

	bool backup;
	assert_string_equal(entry_name(arr, 0, &backup), "save-group-a");
	assert_true(backup);
	assert_string_equal(entry_name(arr, 1, &backup), "save-group-b");
	assert_true(backup);
	assert_string_equal(entry_name(arr, 2, &backup), "save-group-group");
	assert_false(backup);

	obs_data_array_release(arr);
	obs_scene_release(scene);
	drop_input(b);
	drop_input(a);
	drain();
}

/* A NULL array: nothing is kept and the item is unchanged. */
static void save_null_array(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("save-null");
	assert_non_null(scene);
	obs_source_t *input = new_input("save-null-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "save-null-group", false);
	assert_non_null(group);

	obs_sceneitem_save(item, NULL);
	obs_sceneitem_save(group, NULL);

	struct list l = list_items(scene);
	assert_int_equal(l.count, 2);
	assert_ptr_equal(l.items[0], item);
	assert_ptr_equal(l.items[1], group);
	assert_ptr_equal(obs_sceneitem_get_source(item), input);

	obs_scene_release(scene);
	drop_input(input);
	drain();
}

/* Saved items come back in array order as new items at the end of the
 * scene, each with its own "item_add" after it is listed. */
static void add_restores_in_order(void **state)
{
	(void)state;
	obs_scene_t *src = obs_scene_create_private("add-order-src");
	obs_scene_t *dst = obs_scene_create_private("add-order-dst");
	assert_non_null(src);
	assert_non_null(dst);
	obs_source_t *first_input = new_input("add-order-first");
	obs_source_t *second_input = new_input("add-order-second");
	obs_source_t *kept_input = new_input("add-order-kept");
	obs_sceneitem_t *first = obs_scene_add(src, first_input);
	obs_sceneitem_t *second = obs_scene_add(src, second_input);
	obs_sceneitem_t *kept = obs_scene_add(dst, kept_input);
	assert_non_null(first);
	assert_non_null(second);
	assert_non_null(kept);
	obs_sceneitem_set_locked(first, true);
	obs_sceneitem_set_id(first, 500);
	obs_sceneitem_set_id(second, 600);

	obs_data_array_t *arr = obs_data_array_create();
	obs_sceneitem_save(second, arr);
	obs_sceneitem_save(first, arr);

	struct watch w;
	watch_scene(&w, dst);
	obs_sceneitems_add(dst, arr);
	unwatch_scene(&w);

	struct list l = list_items(dst);
	assert_int_equal(l.count, 3);
	assert_ptr_equal(l.items[0], kept);
	assert_ptr_equal(obs_sceneitem_get_source(l.items[1]), second_input);
	assert_ptr_equal(obs_sceneitem_get_source(l.items[2]), first_input);
	assert_int_equal(obs_sceneitem_get_id(l.items[1]), 600);
	assert_int_equal(obs_sceneitem_get_id(l.items[2]), 500);
	assert_false(obs_sceneitem_locked(l.items[1]));
	assert_true(obs_sceneitem_locked(l.items[2]));
	assert_ptr_equal(obs_sceneitem_get_scene(l.items[1]), dst);
	assert_ptr_equal(obs_sceneitem_get_scene(l.items[2]), dst);

	assert_int_equal(w.signals, 2);
	for (int i = 0; i < 2; i++) {
		assert_ptr_equal(w.scenes[i], dst);
		assert_ptr_equal(w.items[i], l.items[i + 1]);
		assert_true(w.last[i]);
	}

	/* The source scene is untouched. */
	struct list s = list_items(src);
	assert_int_equal(s.count, 2);
	assert_ptr_equal(s.items[0], first);
	assert_ptr_equal(s.items[1], second);

	obs_data_array_release(arr);
	obs_scene_release(dst);
	obs_scene_release(src);
	drop_input(kept_input);
	drop_input(second_input);
	drop_input(first_input);
	drain();
}

/* An element whose source is missing and a group backup element are skipped
 * with no signal, as scene_load_item() skips them; the rest still load. */
static void add_skips_missing_and_backups(void **state)
{
	(void)state;
	obs_scene_t *dst = obs_scene_create_private("add-skip-dst");
	assert_non_null(dst);
	obs_source_t *input = new_input("add-skip-input");

	obs_data_array_t *arr = obs_data_array_create();
	obs_data_t *missing = obs_data_create();
	obs_data_set_string(missing, "name", "add-skip-missing");
	obs_data_array_push_back(arr, missing);
	obs_data_release(missing);

	obs_data_t *backup = obs_data_create();
	obs_data_set_string(backup, "name", "add-skip-input");
	obs_data_set_bool(backup, "group_item_backup", true);
	obs_data_array_push_back(arr, backup);
	obs_data_release(backup);

	obs_data_t *by_name = obs_data_create();
	obs_data_set_string(by_name, "name", "add-skip-input");
	obs_data_array_push_back(arr, by_name);
	obs_data_release(by_name);

	struct watch w;
	watch_scene(&w, dst);
	obs_sceneitems_add(dst, arr);
	unwatch_scene(&w);

	struct list l = list_items(dst);
	assert_int_equal(l.count, 1);
	assert_ptr_equal(obs_sceneitem_get_source(l.items[0]), input);
	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.items[0], l.items[0]);

	obs_data_array_release(arr);
	obs_scene_release(dst);
	drop_input(input);
	drain();
}

/* A saved group comes back as one group item: its children's backup
 * elements are skipped. */
static void add_group_round_trip(void **state)
{
	(void)state;
	obs_scene_t *src = obs_scene_create_private("add-group-src");
	obs_scene_t *dst = obs_scene_create_private("add-group-dst");
	assert_non_null(src);
	assert_non_null(dst);
	obs_sceneitem_t *group = obs_scene_add_group2(src, "add-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	obs_source_t *a = new_input("add-group-a");
	assert_non_null(obs_scene_add(inner, a));

	obs_data_array_t *arr = obs_data_array_create();
	obs_sceneitem_save(group, arr);
	assert_int_equal(obs_data_array_count(arr), 2);

	struct watch w;
	watch_scene(&w, dst);
	obs_sceneitems_add(dst, arr);
	unwatch_scene(&w);

	struct list l = list_items(dst);
	assert_int_equal(l.count, 1);
	assert_ptr_equal(obs_sceneitem_get_source(l.items[0]), obs_sceneitem_get_source(group));
	assert_true(obs_sceneitem_is_group(l.items[0]));
	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.items[0], l.items[0]);
	assert_int_equal(list_items(inner).count, 1);

	obs_sceneitem_remove(l.items[0]);
	obs_data_array_release(arr);
	obs_scene_release(dst);
	obs_scene_release(src);
	drop_input(a);
	drain();
}

/* A NULL array does nothing; so does a NULL scene when no element finds a
 * source. */
static void add_null_cases(void **state)
{
	(void)state;
	obs_scene_t *dst = obs_scene_create_private("add-null-dst");
	assert_non_null(dst);

	struct watch w;
	watch_scene(&w, dst);
	obs_sceneitems_add(dst, NULL);
	unwatch_scene(&w);
	assert_int_equal(w.signals, 0);
	assert_int_equal(list_items(dst).count, 0);

	obs_data_array_t *empty = obs_data_array_create();
	obs_sceneitems_add(NULL, empty);
	obs_sceneitems_add(NULL, NULL);

	obs_data_t *missing = obs_data_create();
	obs_data_set_string(missing, "name", "add-null-missing");
	obs_data_array_push_back(empty, missing);
	obs_data_release(missing);
	obs_sceneitems_add(NULL, empty);
	assert_int_equal(obs_data_array_count(empty), 1);

	obs_data_array_release(empty);
	obs_scene_release(dst);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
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
		cmocka_unit_test(save_plain_item),           cmocka_unit_test(save_appends_in_order),
		cmocka_unit_test(save_group_children_first), cmocka_unit_test(save_null_array),
		cmocka_unit_test(add_restores_in_order),     cmocka_unit_test(add_skips_missing_and_backups),
		cmocka_unit_test(add_group_round_trip),      cmocka_unit_test(add_null_cases),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
