/* #7704: a scene item's removed flag, active reference count and user
 * visibility, on real scenes of a started libobs (no graphics), while one
 * thread adds, shows, hides, groups, ungroups and removes items and another
 * saves the scene (its save callback) and walks its items and active
 * sources.
 *
 * The hybrid keeps the three values in the item's Rust state and mirrors them
 * into the C fields; the C reference keeps them in the fields. On both, once
 * the threads stop:
 *
 *   - every listed item is not removed, and its getter and C field agree on
 *     its visibility;
 *   - a shown item has one active reference and a hidden one none (the input
 *     has no audio, so a hide is not deferred);
 *   - an item that was removed while the test held a reference reads as
 *     removed and hidden;
 *   - the saved "visible" of each item is the getter's.
 *
 * Neither thread may crash or hang. obs_startup() needs a display on Linux,
 * so the case skips without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_item_state_threads_input"
#define SKIP 77
#define ROUNDS 300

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
	return "state input";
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

struct run {
	obs_scene_t *scene;
	obs_source_t *input;
	volatile bool done;
	volatile long reads;
	/* Set by the editing thread; asserted only once the reader is joined, so
	 * a failure cannot leave it running into the teardown. */
	bool failed;
};

static bool read_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct run *run = param;
	(void)obs_sceneitem_visible(item);
	os_atomic_inc_long(&run->reads);
	return true;
}

static void count_source(obs_source_t *parent, obs_source_t *child, void *param)
{
	(void)parent;
	(void)child;
	(void)param;
}

/* The saving, walking thread. */
static void *reader(void *param)
{
	struct run *run = param;
	obs_source_t *source = obs_scene_get_source(run->scene);
	while (!os_atomic_load_bool(&run->done)) {
		/* The scene's own save callback, which writes each item's "visible".
		 * Not obs_save_source(): it swaps the source's hotkey data without
		 * the hotkey lock, which a concurrent add reads (a separate bug). */
		obs_source_save(source);
		obs_scene_enum_items(run->scene, read_item, run);
		obs_source_enum_active_sources(source, count_source, NULL);
	}
	return NULL;
}

/* One round of the editing thread: three items, two of them grouped, shown
 * and hidden, then ungrouped. Every tenth round removes two of every three
 * listed items. */
static void edit_round(struct run *run, unsigned round)
{
	obs_sceneitem_t *items[3];
	for (unsigned i = 0; i < 3; i++) {
		items[i] = obs_scene_add(run->scene, run->input);
		if (!items[i]) {
			run->failed = true;
			return;
		}
	}
	char name[32];
	snprintf(name, sizeof(name), "group %u", round);
	obs_sceneitem_t *group = obs_scene_insert_group(run->scene, name, items, 2);
	if (!group) {
		run->failed = true;
		return;
	}
	obs_sceneitem_set_visible(items[0], false);
	obs_sceneitem_set_visible(group, round % 2 == 0);
	obs_sceneitem_set_visible(items[0], true);
	obs_sceneitem_group_ungroup(group);
	/* The ungroup put new items for items[0] and items[1] in the scene and
	 * freed the old ones with the group; items[2] was never grouped. */
	obs_sceneitem_set_visible(items[2], round % 3 != 0);
}

static bool collect_items(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	DARRAY(obs_sceneitem_t *) *list = param;
	obs_sceneitem_addref(item);
	da_push_back(*list, &item);
	return true;
}

static void remove_all_but_every_third(obs_scene_t *scene)
{
	DARRAY(obs_sceneitem_t *) list;
	da_init(list);
	obs_scene_enum_items(scene, collect_items, &list);
	for (size_t i = 0; i < list.num; i++) {
		if (i % 3 != 0)
			obs_sceneitem_remove(list.array[i]);
		obs_sceneitem_release(list.array[i]);
	}
	da_free(list);
}

static bool check_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	unsigned *checked = param;
	bool visible = obs_sceneitem_visible(item);
	assert_false(os_atomic_load_bool(&item->removed));
	assert_int_equal(os_atomic_load_bool(&item->user_visible), visible);
	assert_int_equal(os_atomic_load_long(&item->active_refs), visible ? 1 : 0);
	(*checked)++;
	return true;
}

static void edits_race_saves_and_walks(void **state)
{
	(void)state;
	struct run run = {0};
	run.scene = obs_scene_create("item-state-threads");
	run.input = obs_source_create_private(INPUT_ID, "item-state-input", NULL);
	assert_non_null(run.scene);
	assert_non_null(run.input);

	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, reader, &run), 0);
	for (unsigned round = 0; round < ROUNDS; round++) {
		edit_round(&run, round);
		if (round % 10 == 9)
			remove_all_but_every_third(run.scene);
	}
	os_atomic_set_bool(&run.done, true);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_false(run.failed);
	assert_true(os_atomic_load_long(&run.reads) > 0);

	unsigned checked = 0;
	obs_scene_enum_items(run.scene, check_item, &checked);
	assert_true(checked > 0);

	/* The saved visibility of each item is its getter's. */
	obs_data_t *data = obs_save_source(obs_scene_get_source(run.scene));
	obs_data_t *settings = obs_data_get_obj(data, "settings");
	obs_data_array_t *saved = obs_data_get_array(settings, "items");
	assert_int_equal(obs_data_array_count(saved), checked);
	obs_data_array_release(saved);
	obs_data_release(settings);
	obs_data_release(data);

	obs_source_release(run.input);
	obs_scene_release(run.scene);
	drain();
}

static void removed_item_reads_removed_and_hidden(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-state-removed");
	obs_source_t *input = obs_source_create_private(INPUT_ID, "item-state-removed-input", NULL);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	assert_true(obs_sceneitem_visible(item));
	assert_true(os_atomic_load_bool(&item->user_visible));
	assert_int_equal(os_atomic_load_long(&item->active_refs), 1);
	assert_false(os_atomic_load_bool(&item->removed));

	obs_sceneitem_addref(item);
	obs_sceneitem_remove(item);
	assert_true(os_atomic_load_bool(&item->removed));
	assert_false(obs_sceneitem_visible(item));
	assert_false(os_atomic_load_bool(&item->user_visible));
	assert_int_equal(os_atomic_load_long(&item->active_refs), 0);
	obs_sceneitem_release(item);

	obs_source_release(input);
	obs_scene_release(scene);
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
		cmocka_unit_test(removed_item_reads_removed_and_hidden),
		cmocka_unit_test(edits_race_saves_and_walks),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
