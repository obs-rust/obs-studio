/* Characterizes obs_scene_add_internal() (#7295), the new scene item that
 * obs_scene_add(), obs_scene_add_group2(), obs_scene_insert_group(),
 * obs_sceneitem_group_ungroup() and scene_load_item() link into a scene, on
 * real scenes of a started libobs (no graphics):
 *
 *   - a NULL scene or source adds nothing;
 *   - a removed source, and a source whose add would recurse (the scene's own
 *     source, or a scene that holds this one), are refused: nothing is added,
 *     and the reference taken is given back (the source is destroyed once the
 *     test lets it go);
 *   - ids count up per scene from 1, and a loaded item keeps the id it was
 *     saved with without using the counter;
 *   - an item goes to the end of the list, or right after the item it is
 *     inserted after (obs_scene_insert_group() after its last item,
 *     obs_sceneitem_group_ungroup() after the group, in the group's order);
 *   - the new item's defaults: its scene, one reference and one active
 *     reference, top-left alignment, scale 1, unlocked, user-visible, new
 *     private settings, the scene's coordinate mode, and is_group / is_scene
 *     from its source;
 *   - a source with audio starts not visible with one queued show action, at
 *     a time taken during the add; any other source starts visible with none;
 *   - an item of a public scene has a visibility hotkey pair, one of a
 *     private scene none; renaming the source renames the pair's
 *     descriptions.
 *
 * test_scene_add, test_scene_add_group, test_scene_insert_group,
 * test_sceneitem_group_ungroup and test_scene_load cover their callers;
 * test_scene_dimensions the new item's scale reference;
 * test_sceneitem_init_hotkeys the registration.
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

#define VIDEO_ID "scene_add_internal_video"
#define AUDIO_ID "scene_add_internal_audio"
#define SKIP 77

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "add internal input";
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

static obs_source_t *new_input(const char *id, const char *name)
{
	obs_source_t *input = obs_source_create_private(id, name, NULL);
	assert_non_null(input);
	return input;
}

/* Releases the test's reference and checks it was the last one. */
static void release_last(obs_source_t *source)
{
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	obs_source_release(source);
	drain();
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
}

static void release_scene_last(obs_scene_t *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	obs_scene_release(scene);
	drain();
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
}

#define MAX_ITEMS 8

struct items {
	obs_sceneitem_t *item[MAX_ITEMS];
	size_t count;
};

static bool collect(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct items *items = param;
	assert_true(items->count < MAX_ITEMS);
	items->item[items->count++] = item;
	return true;
}

static struct items items_of(obs_scene_t *scene)
{
	struct items items = {{NULL}, 0};
	obs_scene_enum_items(scene, collect, &items);
	return items;
}

/* The scene's items, by source, in list order; the prev links agree. */
static void assert_order(obs_scene_t *scene, obs_source_t *const *sources, size_t count)
{
	struct items items = items_of(scene);
	assert_int_equal(items.count, count);
	for (size_t i = 0; i < count; i++) {
		if (obs_sceneitem_get_source(items.item[i]) != sources[i]) {
			fprintf(stderr, "item %zu is %s, expected %s\n", i,
				obs_source_get_name(obs_sceneitem_get_source(items.item[i])),
				obs_source_get_name(sources[i]));
			fail();
		}
		assert_ptr_equal(items.item[i]->prev, i ? items.item[i - 1] : NULL);
	}
	assert_ptr_equal(scene->first_item, count ? items.item[0] : NULL);
}

static void null_scene_or_source_adds_nothing(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("add-internal-null");
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-null-input");

	assert_null(obs_scene_add(NULL, input));
	assert_null(obs_scene_add(scene, NULL));
	assert_order(scene, NULL, 0);

	release_last(input);
	release_scene_last(scene);
}

static void a_removed_source_is_refused(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("add-internal-removed");
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-removed-input");

	obs_source_remove(input);
	assert_null(obs_scene_add(scene, input));
	assert_order(scene, NULL, 0);

	/* The next add takes the first id: the refused one used none. */
	obs_source_t *other = new_input(VIDEO_ID, "add-internal-removed-other");
	obs_sceneitem_t *item = obs_scene_add(scene, other);
	assert_non_null(item);
	assert_int_equal(obs_sceneitem_get_id(item), 1);

	release_last(input);
	obs_source_release(other);
	release_scene_last(scene);
}

static void a_recursive_add_is_refused(void **state)
{
	(void)state;
	obs_scene_t *outer = obs_scene_create_private("add-internal-outer");
	obs_scene_t *inner = obs_scene_create_private("add-internal-inner");
	obs_source_t *outer_source = obs_scene_get_source(outer);
	obs_source_t *inner_source = obs_scene_get_source(inner);

	/* Its own source. */
	assert_null(obs_scene_add(outer, outer_source));
	assert_order(outer, NULL, 0);

	/* A scene that holds this one. */
	obs_sceneitem_t *nested = obs_scene_add(outer, inner_source);
	assert_non_null(nested);
	assert_null(obs_scene_add(inner, outer_source));
	assert_order(inner, NULL, 0);
	assert_order(outer, &inner_source, 1);

	/* Neither refused add kept a reference or used an id. */
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-recursive-input");
	obs_sceneitem_t *item = obs_scene_add(inner, input);
	assert_int_equal(obs_sceneitem_get_id(item), 1);
	assert_int_equal(obs_sceneitem_get_id(nested), 1);
	obs_source_release(input);

	release_scene_last(outer);
	release_scene_last(inner);
}

static void ids_count_up_and_a_loaded_id_is_kept(void **state)
{
	(void)state;
	obs_scene_t *a = obs_scene_create_private("add-internal-ids-a");
	obs_scene_t *b = obs_scene_create_private("add-internal-ids-b");
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-ids-input");

	assert_int_equal(obs_sceneitem_get_id(obs_scene_add(a, input)), 1);
	assert_int_equal(obs_sceneitem_get_id(obs_scene_add(a, input)), 2);
	assert_int_equal(obs_sceneitem_get_id(obs_scene_add(b, input)), 1);
	assert_int_equal(obs_sceneitem_get_id(obs_scene_add(a, input)), 3);

	/* A saved item keeps its id; one saved with 0 takes the counter's. */
	obs_source_t *named = obs_source_create(VIDEO_ID, "add-internal-ids-named", NULL, NULL);
	assert_non_null(named);
	obs_data_t *settings = obs_data_create();
	obs_data_array_t *array = obs_data_array_create();
	const int64_t saved_ids[] = {42, 0, -7};
	for (size_t i = 0; i < 3; i++) {
		obs_data_t *item = obs_data_create();
		obs_data_set_string(item, "name", "add-internal-ids-named");
		obs_data_set_int(item, "id", saved_ids[i]);
		obs_data_array_push_back(array, item);
		obs_data_release(item);
	}
	obs_data_set_array(settings, "items", array);
	obs_data_array_release(array);
	obs_source_t *loaded_source = obs_source_create_private("scene", "add-internal-ids-loaded", settings);
	obs_data_release(settings);
	assert_non_null(loaded_source);
	obs_source_load(loaded_source);
	obs_scene_t *loaded = obs_scene_from_source(loaded_source);

	struct items items = items_of(loaded);
	assert_int_equal(items.count, 3);
	assert_int_equal(obs_sceneitem_get_id(items.item[0]), 42);
	assert_int_equal(obs_sceneitem_get_id(items.item[1]), 1);
	assert_int_equal(obs_sceneitem_get_id(items.item[2]), -7);
	assert_int_equal(obs_sceneitem_get_id(obs_scene_add(loaded, input)), 2);

	obs_source_release(loaded_source);
	obs_source_remove(named);
	obs_source_release(named);
	obs_source_release(input);
	release_scene_last(a);
	release_scene_last(b);
}

static void items_go_to_the_end_or_after_the_one_given(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("add-internal-order");
	obs_source_t *s[4];
	obs_sceneitem_t *item[4];
	for (size_t i = 0; i < 4; i++) {
		char name[64];
		snprintf(name, sizeof(name), "add-internal-order-%zu", i);
		s[i] = new_input(VIDEO_ID, name);
		item[i] = obs_scene_add(scene, s[i]);
	}
	assert_order(scene, s, 4);

	/* The group goes right after the last item it groups (1), which then
	 * moves into it: [0, g, 2, 3]. */
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "add-internal-order-g", &item[1], 1);
	assert_non_null(group);
	obs_source_t *g = obs_sceneitem_get_source(group);
	obs_source_t *after_insert[] = {s[0], g, s[2], s[3]};
	assert_order(scene, after_insert, 4);

	/* obs_sceneitem_group_add_item() puts the item at the group's top. */
	obs_sceneitem_group_add_item(group, item[3]);
	obs_scene_t *group_scene = obs_sceneitem_group_get_scene(group);
	obs_source_t *in_group[] = {s[3], s[1]};
	assert_order(group_scene, in_group, 2);

	/* Ungrouping inserts the group's items right after it, in its order,
	 * before what followed it. */
	obs_sceneitem_group_ungroup(group);
	obs_source_t *after_ungroup[] = {s[0], s[3], s[1], s[2]};
	assert_order(scene, after_ungroup, 4);

	for (size_t i = 0; i < 4; i++)
		obs_source_release(s[i]);
	release_scene_last(scene);
}

static void the_defaults_of_a_new_item(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("add-internal-defaults");
	obs_scene_t *nested = obs_scene_create_private("add-internal-defaults-nested");
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-defaults-input");

	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);
	assert_ptr_equal(item->source, input);
	assert_int_equal(os_atomic_load_long(&item->ref), 1);
	assert_int_equal(os_atomic_load_long(&item->active_refs), 1);
	assert_int_equal(obs_sceneitem_get_alignment(item), OBS_ALIGN_TOP | OBS_ALIGN_LEFT);
	assert_true(item->scale.x == 1.0f && item->scale.y == 1.0f);
	assert_false(obs_sceneitem_locked(item));
	assert_true(obs_sceneitem_visible(item));
	assert_true(os_atomic_load_bool(&item->user_visible));
	assert_non_null(item->private_settings);
	assert_false(item->is_group);
	assert_false(item->is_scene);
	assert_int_equal(item->absolute_coordinates, scene->absolute_coordinates);
	assert_int_equal(obs_sceneitem_get_bounds_type(item), OBS_BOUNDS_NONE);

	obs_sceneitem_t *scene_item = obs_scene_add(scene, obs_scene_get_source(nested));
	assert_true(scene_item->is_scene);
	assert_false(scene_item->is_group);

	obs_sceneitem_t *group = obs_scene_add_group2(scene, "add-internal-defaults-g", false);
	assert_true(group->is_group);
	assert_false(group->is_scene);

	/* The coordinate mode is the scene's at the add. */
	for (int absolute = 0; absolute < 2; absolute++) {
		obs_scene_t *other = obs_scene_create_private("add-internal-defaults-mode");
		other->absolute_coordinates = absolute;
		obs_sceneitem_t *moded = obs_scene_add(other, input);
		assert_int_equal(moded->absolute_coordinates, absolute);
		/* An absolute item keeps its zero position; a relative one
		 * converts it against the scene, 0x0 with no video. */
		if (absolute)
			assert_true(moded->pos.x == 0.0f && moded->pos.y == 0.0f);
		obs_scene_release(other);
	}

	obs_source_release(input);
	release_scene_last(scene);
	release_scene_last(nested);
}

static void an_audio_source_starts_hidden_with_a_show(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create_private("add-internal-audio");
	obs_source_t *audio = new_input(AUDIO_ID, "add-internal-audio-input");
	obs_source_t *video = new_input(VIDEO_ID, "add-internal-audio-video");

	uint64_t before = os_gettime_ns();
	obs_sceneitem_t *heard = obs_scene_add(scene, audio);
	uint64_t after = os_gettime_ns();
	assert_non_null(heard);
	assert_false(os_atomic_load_bool(&heard->visible));
	assert_true(obs_sceneitem_visible(heard));
	assert_int_equal(heard->audio_actions.num, 1);
	assert_true(heard->audio_actions.array[0].visible);
	uint64_t ts = heard->audio_actions.array[0].timestamp;
	if (ts < before || ts > after) {
		fprintf(stderr, "action time %llu outside [%llu, %llu]\n", (unsigned long long)ts,
			(unsigned long long)before, (unsigned long long)after);
		fail();
	}

	obs_sceneitem_t *seen = obs_scene_add(scene, video);
	assert_true(os_atomic_load_bool(&seen->visible));
	assert_int_equal(seen->audio_actions.num, 0);

	obs_source_release(audio);
	obs_source_release(video);
	release_scene_last(scene);
}

struct key_lookup {
	const char *name;
	const char *description;
	unsigned count;
};

static bool find_key(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	struct key_lookup *lookup = data;
	if (strcmp(obs_hotkey_get_name(key), lookup->name) == 0) {
		lookup->description = obs_hotkey_get_description(key);
		lookup->count++;
	}
	return true;
}

static struct key_lookup lookup_key(obs_sceneitem_t *item, bool show)
{
	static char name[96];
	snprintf(name, sizeof(name), "libobs.%s_scene_item.%lld", show ? "show" : "hide",
		 (long long)obs_sceneitem_get_id(item));
	struct key_lookup lookup = {name, NULL, 0};
	obs_enum_hotkeys(find_key, &lookup);
	return lookup;
}

static void hotkeys_only_in_a_public_scene_and_renamed(void **state)
{
	(void)state;
	obs_scene_t *pub = obs_scene_create("add-internal-hotkeys-public");
	obs_scene_t *priv = obs_scene_create_private("add-internal-hotkeys-private");
	obs_source_t *input = new_input(VIDEO_ID, "add-internal-hotkeys-before");

	obs_sceneitem_t *hidden = obs_scene_add(priv, input);
	assert_int_equal(hidden->toggle_visibility, OBS_INVALID_HOTKEY_PAIR_ID);

	obs_sceneitem_t *item = obs_scene_add(pub, input);
	assert_int_not_equal(item->toggle_visibility, OBS_INVALID_HOTKEY_PAIR_ID);
	for (int show = 0; show < 2; show++) {
		struct key_lookup key = lookup_key(item, show);
		assert_int_equal(key.count, 1);
		assert_non_null(key.description);
		assert_non_null(strstr(key.description, "add-internal-hotkeys-before"));
	}

	obs_source_set_name(input, "add-internal-hotkeys-after");
	for (int show = 0; show < 2; show++) {
		struct key_lookup key = lookup_key(item, show);
		assert_int_equal(key.count, 1);
		assert_non_null(strstr(key.description, "add-internal-hotkeys-after"));
		assert_null(strstr(key.description, "add-internal-hotkeys-before"));
	}
	assert_int_equal(hidden->toggle_visibility, OBS_INVALID_HOTKEY_PAIR_ID);

	obs_source_release(input);
	obs_source_remove(obs_scene_get_source(pub));
	release_scene_last(pub);
	release_scene_last(priv);
}

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	struct obs_source_info input = {
		.id = VIDEO_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = data_create,
		.destroy = data_destroy,
		.get_width = input_width,
		.get_height = input_height,
	};
	obs_register_source(&input);
	input.id = AUDIO_ID;
	input.output_flags = OBS_SOURCE_AUDIO;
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
		cmocka_unit_test(null_scene_or_source_adds_nothing),
		cmocka_unit_test(a_removed_source_is_refused),
		cmocka_unit_test(a_recursive_add_is_refused),
		cmocka_unit_test(ids_count_up_and_a_loaded_id_is_kept),
		cmocka_unit_test(items_go_to_the_end_or_after_the_one_given),
		cmocka_unit_test(the_defaults_of_a_new_item),
		cmocka_unit_test(an_audio_source_starts_hidden_with_a_show),
		cmocka_unit_test(hotkeys_only_in_a_public_scene_and_renamed),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
