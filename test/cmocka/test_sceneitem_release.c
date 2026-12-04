/* Characterizes obs_sceneitem_release() and the destroy it runs at the last
 * reference, on real items of a started libobs (no graphics): NULL does
 * nothing and logs nothing; a release that leaves the count positive, or
 * takes an already non-positive count further down, leaves the item, its
 * hotkey pair and its source alone; the release that takes the count to 0
 * frees what the item holds: its texrender and audio action queue, its
 * reference to the source, the show and hide transitions and the private
 * settings, its visibility hotkey pair, and its connection to the source's
 * "rename" signal, while another item of the same source keeps its own.
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_release_input"
#define SKIP 77

static unsigned diagnostics;

static void count_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
	diagnostics++;
}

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
	return "release input";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void input_destroy(void *data)
{
	(void)data;
}

static long source_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->context.control->ref.refs);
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
		lookup->count++;
		if (lookup->description)
			assert_string_equal(obs_hotkey_get_description(key), lookup->description);
	}
	return true;
}

/* How many visibility hotkeys named after the item (by its id) exist; a
 * description, when given, must match each of them. */
static unsigned item_keys(int64_t id, bool show, const char *description)
{
	char name[96];
	snprintf(name, sizeof(name), "libobs.%s_scene_item.%lld", show ? "show" : "hide", (long long)id);
	struct key_lookup lookup = {name, description, 0};
	obs_enum_hotkeys(find_key, &lookup);
	return lookup.count;
}

static void assert_keys(int64_t id, unsigned count)
{
	assert_int_equal(item_keys(id, true, NULL), count);
	assert_int_equal(item_keys(id, false, NULL), count);
}

static obs_source_t *create_input(const char *name)
{
	obs_source_t *source = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(source);
	return source;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static void null_is_silent(void **state)
{
	(void)state;
	log_handler_t previous;
	void *param;
	base_get_log_handler(&previous, &param);
	diagnostics = 0;
	base_set_log_handler(count_log, NULL);
	obs_sceneitem_release(NULL);
	base_set_log_handler(previous, param);
	assert_int_equal(diagnostics, 0);
}

/* Only the release that takes the stored count to 0 destroys; every other
 * result, positive or already negative, leaves the item as it is. */
static void only_the_last_release_destroys(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("release-counts");
	obs_source_t *source = create_input("counted");
	long refs = source_refs(source);
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	int64_t id = obs_sceneitem_get_id(item);
	obs_data_t *settings = item->private_settings;
	assert_int_equal(item->ref, 1);
	assert_int_equal(source_refs(source), refs + 1);
	assert_keys(id, 1);

	for (long i = 1; i <= 3; i++) {
		obs_sceneitem_addref(item);
		assert_int_equal(item->ref, 1 + i);
	}
	for (long i = 3; i >= 1; i--) {
		obs_sceneitem_release(item);
		assert_int_equal(item->ref, i);
		assert_ptr_equal(item->source, source);
		assert_ptr_equal(item->private_settings, settings);
		assert_int_equal(source_refs(source), refs + 1);
		assert_keys(id, 1);
	}

	/* Counts already at or below 0 go on down without a destroy
	 * (characterized, not endorsed). */
	const long counts[] = {0, -1, -5, LONG_MIN + 1};
	for (size_t i = 0; i < sizeof(counts) / sizeof(*counts); i++) {
		item->ref = counts[i];
		obs_sceneitem_release(item);
		assert_int_equal(item->ref, counts[i] - 1);
		assert_ptr_equal(item->source, source);
		assert_ptr_equal(item->private_settings, settings);
		assert_int_equal(source_refs(source), refs + 1);
		assert_keys(id, 1);
	}
	item->ref = 1;
	assert_ptr_equal(obs_scene_find_sceneitem_by_id(scene, id), item);

	/* The scene's own reference is the last: removal destroys the item. */
	obs_sceneitem_remove(item);
	assert_keys(id, 0);
	assert_int_equal(source_refs(source), refs);
	assert_null(obs_scene_find_sceneitem_by_id(scene, id));

	obs_source_release(source);
	obs_scene_release(scene);
	drain();
}

struct held {
	obs_sceneitem_t *item;
	int64_t id;
	obs_data_t *settings;
};

/* An item held only by the test: removed from its scene (which clears its
 * transitions) with one reference left, then given new transitions. */
static struct held hold_removed(obs_scene_t *scene, obs_source_t *source, obs_source_t *show, obs_source_t *hide)
{
	struct held held = {obs_scene_add(scene, source), 0, NULL};
	assert_non_null(held.item);
	held.id = obs_sceneitem_get_id(held.item);
	obs_sceneitem_addref(held.item);
	held.settings = obs_sceneitem_get_private_settings(held.item);
	obs_data_set_string(held.settings, "kept", "yes");
	obs_sceneitem_remove(held.item);
	assert_int_equal(held.item->ref, 1);
	assert_null(held.item->show_transition);
	assert_null(held.item->hide_transition);
	obs_sceneitem_set_transition(held.item, true, show);
	obs_sceneitem_set_transition(held.item, false, hide);
	return held;
}

static void last_release_frees_what_the_item_holds(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("release-holdings");
	obs_source_t *source = create_input("holder");
	obs_source_t *show = create_input("show transition");
	obs_source_t *hide = create_input("hide transition");
	obs_sceneitem_t *sibling = obs_scene_add(scene, source);
	assert_non_null(sibling);
	int64_t sibling_id = obs_sceneitem_get_id(sibling);

	/* Two otherwise identical held items: the full one also has a texrender
	 * and a queued audio action, which its destroy frees. */
	long allocations[2];
	for (int full = 0; full < 2; full++) {
		long refs = source_refs(source);
		long show_refs = source_refs(show);
		long hide_refs = source_refs(hide);
		struct held held = hold_removed(scene, source, show, hide);
		assert_int_equal(source_refs(show), show_refs + 1);
		assert_int_equal(source_refs(hide), hide_refs + 1);
		assert_keys(held.id, 1);
		if (full) {
			held.item->item_render = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
			assert_non_null(held.item->item_render);
			struct item_action action = {true, 1234};
			da_push_back(held.item->audio_actions, &action);
		}
		long before = bnum_allocs();
		obs_sceneitem_release(held.item);
		allocations[full] = before - bnum_allocs();

		assert_int_equal(source_refs(source), refs);
		assert_int_equal(source_refs(show), show_refs);
		assert_int_equal(source_refs(hide), hide_refs);
		assert_keys(held.id, 0);
		assert_keys(sibling_id, 1);
		/* The item gave back its own reference to the private settings,
		 * not the test's. */
		assert_string_equal(obs_data_get_string(held.settings, "kept"), "yes");
		obs_data_release(held.settings);
	}
	assert_int_equal(allocations[1] - allocations[0], 2);

	/* The destroyed items no longer answer the source's rename; the sibling
	 * still does. */
	obs_source_set_name(source, "renamed");
	assert_int_equal(item_keys(sibling_id, true, "Show renamed"), 1);
	assert_int_equal(item_keys(sibling_id, false, "Hide renamed"), 1);

	obs_sceneitem_remove(sibling);
	obs_source_release(hide);
	obs_source_release(show);
	obs_source_release(source);
	obs_scene_release(scene);
	drain();
}

/* The source outlives the item: the last release drops exactly the item's
 * reference and disconnects only that item's rename handler, so a rename
 * after the release reaches no freed item. */
static void source_outlives_the_item(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("release-outlived");
	obs_source_t *source = create_input("outlived");
	long refs = source_refs(source);
	struct held held = hold_removed(scene, source, NULL, NULL);
	assert_int_equal(source_refs(source), refs + 1);
	obs_sceneitem_release(held.item);
	assert_int_equal(source_refs(source), refs);
	assert_keys(held.id, 0);
	obs_data_release(held.settings);
	obs_source_set_name(source, "outlived again");
	assert_string_equal(obs_source_get_name(source), "outlived again");

	obs_source_release(source);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	obs_hotkeys_set_sceneitem_hotkeys_translations("Show %1", "Hide %1");
	struct obs_source_info info = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.get_name = input_name,
		.create = input_create,
		.destroy = input_destroy,
	};
	obs_register_source(&info);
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
		cmocka_unit_test(null_is_silent),
		cmocka_unit_test(only_the_last_release_destroys),
		cmocka_unit_test(last_release_frees_what_the_item_holds),
		cmocka_unit_test(source_outlives_the_item),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
