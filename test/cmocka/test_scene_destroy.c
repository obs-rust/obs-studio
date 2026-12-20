/* Characterization of scene_destroy() (libobs/obs-scenes-destroy.c.h, #7353),
 * the .destroy callback of the scene and group source types. It empties the
 * scene (remove_all_items(), #7184), destroys the scene's video and audio
 * mutexes and frees the scene. On real libobs (no graphics):
 *
 * - releasing the last reference to a scene with items sends one
 *   "item_remove" per item, in list order, and each item's source, held
 *   only by its item, is destroyed;
 * - a nested scene, held only by its item, is destroyed with the outer
 *   scene and emptied the same way;
 * - a group with items is destroyed with its scene and emptied the same way,
 *   an empty group and an empty scene are destroyed with no "item_remove";
 * - nothing allocated for any of them is left: bnum_allocs() returns to
 *   where it was before the scene was created.
 *
 * obs_startup() may fail without a display on Linux; the cases then skip. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "test_scene_destroy_box"
#define MAX_LOG 16

static bool obs_up;
static volatile long destroyed;

static const char *box_name(void *type_data)
{
	(void)type_data;
	return "box";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
	os_atomic_inc_long(&destroyed);
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 16;
}

static void register_box(void)
{
	struct obs_source_info info;
	memset(&info, 0, sizeof(info));
	info.id = BOX_ID;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = box_name;
	info.create = box_create;
	info.destroy = box_destroy;
	info.get_width = box_size;
	info.get_height = box_size;
	obs_register_source(&info);
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* ------------------------------------------------------------------------ */
/* The item_remove signals and the scene destroys                           */

struct removal {
	/* The scene's source name and the item's source name. */
	char scene[64];
	char item[64];
};

struct log {
	pthread_mutex_t mutex;
	struct removal entries[MAX_LOG];
	size_t count;
	size_t scene_destroys;
};

static struct log removals;

static void log_reset(void)
{
	pthread_mutex_lock(&removals.mutex);
	memset(removals.entries, 0, sizeof(removals.entries));
	removals.count = 0;
	removals.scene_destroys = 0;
	pthread_mutex_unlock(&removals.mutex);
	os_atomic_set_long(&destroyed, 0);
}

static void on_item_remove(void *param, calldata_t *cd)
{
	(void)param;
	obs_scene_t *scene = calldata_ptr(cd, "scene");
	obs_sceneitem_t *item = calldata_ptr(cd, "item");

	struct removal entry = {0};
	snprintf(entry.scene, sizeof(entry.scene), "%s", obs_source_get_name(obs_scene_get_source(scene)));
	snprintf(entry.item, sizeof(entry.item), "%s", obs_source_get_name(obs_sceneitem_get_source(item)));

	pthread_mutex_lock(&removals.mutex);
	if (removals.count < MAX_LOG)
		removals.entries[removals.count] = entry;
	removals.count++;
	pthread_mutex_unlock(&removals.mutex);
}

static void on_destroy(void *param, calldata_t *cd)
{
	(void)param;
	(void)cd;
	pthread_mutex_lock(&removals.mutex);
	removals.scene_destroys++;
	pthread_mutex_unlock(&removals.mutex);
}

static void watch_scene(obs_scene_t *scene)
{
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(sh, "item_remove", on_item_remove, NULL);
	signal_handler_connect(sh, "destroy", on_destroy, NULL);
}

struct expected_removal {
	const char *scene;
	const char *item;
};

/* The removals must be `expected`, in order, each one once, and
 * `scene_destroys` watched scenes must have been destroyed. */
static void assert_removals(const struct expected_removal *expected, size_t count, size_t scene_destroys)
{
	pthread_mutex_lock(&removals.mutex);
	assert_int_equal(removals.count, count);
	for (size_t i = 0; i < count; i++) {
		assert_string_equal(removals.entries[i].scene, expected[i].scene);
		assert_string_equal(removals.entries[i].item, expected[i].item);
	}
	assert_int_equal(removals.scene_destroys, scene_destroys);
	pthread_mutex_unlock(&removals.mutex);
}

static bool source_found(const char *name)
{
	obs_source_t *source = obs_get_source_by_name(name);
	obs_source_release(source);
	return source != NULL;
}

/* A box held only by the item `scene` adds for it. */
static void add_box(obs_scene_t *scene, const char *name)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(obs_scene_add(scene, box));
	obs_source_release(box);
}

/* The name of the source of `scene`'s item `index`, bottom first. */
static void item_name(obs_scene_t *scene, size_t index, char *out, size_t size)
{
	obs_sceneitem_t *item = scene->first_item;
	for (size_t i = 0; i < index; i++) {
		assert_non_null(item);
		item = item->next;
	}
	assert_non_null(item);
	snprintf(out, size, "%s", obs_source_get_name(obs_sceneitem_get_source(item)));
}

/* ------------------------------------------------------------------------ */
/* Cases                                                                     */

static void destroy_scene_with_items(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	long before = bnum_allocs();

	obs_scene_t *scene = obs_scene_create_private("destroy items");
	const char *names[] = {"sd items a", "sd items b", "sd items c"};
	for (size_t i = 0; i < 3; i++)
		add_box(scene, names[i]);
	watch_scene(scene);

	obs_scene_release(scene);
	drain();

	const struct expected_removal expected[] = {
		{"destroy items", "sd items a"},
		{"destroy items", "sd items b"},
		{"destroy items", "sd items c"},
	};
	assert_removals(expected, 3, 1);
	for (size_t i = 0; i < 3; i++)
		assert_false(source_found(names[i]));
	assert_int_equal(os_atomic_load_long(&destroyed), 3);
	assert_int_equal(bnum_allocs(), before);
}

static void destroy_nested_scene(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	long before = bnum_allocs();

	obs_scene_t *inner = obs_scene_create_private("destroy inner");
	add_box(inner, "sd inner a");
	add_box(inner, "sd inner b");
	watch_scene(inner);

	obs_scene_t *outer = obs_scene_create_private("destroy outer");
	add_box(outer, "sd outer a");
	assert_non_null(obs_scene_add(outer, obs_scene_get_source(inner)));
	add_box(outer, "sd outer b");
	watch_scene(outer);
	/* Only the outer scene's item holds the inner scene now. */
	obs_scene_release(inner);

	obs_scene_release(outer);
	drain();

	/* The outer scene's walk first; the inner scene is emptied when its
	 * item, released after that walk, drops its last reference. */
	const struct expected_removal expected[] = {
		{"destroy outer", "sd outer a"}, {"destroy outer", "destroy inner"}, {"destroy outer", "sd outer b"},
		{"destroy inner", "sd inner a"}, {"destroy inner", "sd inner b"},
	};
	assert_removals(expected, 5, 2);
	assert_false(source_found("sd outer a"));
	assert_false(source_found("sd outer b"));
	assert_false(source_found("sd inner a"));
	assert_false(source_found("sd inner b"));
	assert_int_equal(os_atomic_load_long(&destroyed), 4);
	assert_int_equal(bnum_allocs(), before);
}

static void destroy_group_with_items(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	long before = bnum_allocs();

	obs_scene_t *scene = obs_scene_create_private("destroy group scene");
	add_box(scene, "sd group top");
	add_box(scene, "sd group in 1");
	add_box(scene, "sd group in 2");

	obs_sceneitem_t *inside[2] = {obs_scene_find_source(scene, "sd group in 1"),
				      obs_scene_find_source(scene, "sd group in 2")};
	obs_sceneitem_t *group_item = obs_scene_insert_group(scene, "sd group", inside, 2);
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	assert_non_null(group);
	watch_scene(scene);
	watch_scene(group);

	char top0[64], top1[64], in0[64], in1[64];
	item_name(scene, 0, top0, sizeof(top0));
	item_name(scene, 1, top1, sizeof(top1));
	item_name(group, 0, in0, sizeof(in0));
	item_name(group, 1, in1, sizeof(in1));

	obs_scene_release(scene);
	drain();

	const struct expected_removal expected[] = {
		{"destroy group scene", top0},
		{"destroy group scene", top1},
		{"sd group", in0},
		{"sd group", in1},
	};
	assert_removals(expected, 4, 2);
	assert_false(source_found("sd group top"));
	assert_false(source_found("sd group in 1"));
	assert_false(source_found("sd group in 2"));
	assert_false(source_found("sd group"));
	assert_int_equal(os_atomic_load_long(&destroyed), 3);
	assert_int_equal(bnum_allocs(), before);
}

static void destroy_empty_group(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	long before = bnum_allocs();

	obs_scene_t *scene = obs_scene_create_private("destroy empty group scene");
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "sd empty group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	assert_non_null(group);
	assert_null(group->first_item);
	watch_scene(scene);
	watch_scene(group);

	obs_scene_release(scene);
	drain();

	const struct expected_removal expected[] = {
		{"destroy empty group scene", "sd empty group"},
	};
	assert_removals(expected, 1, 2);
	assert_false(source_found("sd empty group"));
	assert_int_equal(bnum_allocs(), before);
}

static void destroy_empty_scene(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	long before = bnum_allocs();

	obs_scene_t *scene = obs_scene_create_private("destroy empty");
	watch_scene(scene);
	obs_scene_release(scene);
	drain();

	assert_removals(NULL, 0, 1);
	assert_int_equal(bnum_allocs(), before);
}

/* One scene with a box, a nested scene and a group, created and destroyed
 * before the cases, so their bnum_allocs() baselines do not count what
 * libobs allocates once (the source type lookups, the hotkey tables). */
static void warm_up(void)
{
	obs_scene_t *inner = obs_scene_create_private("destroy warm inner");
	obs_scene_t *scene = obs_scene_create_private("destroy warm");
	add_box(scene, "sd warm box");
	obs_scene_add(scene, obs_scene_get_source(inner));
	obs_scene_release(inner);
	obs_scene_add_group(scene, "sd warm group");
	watch_scene(scene);
	obs_scene_release(scene);
	drain();
}

int main(void)
{
	pthread_mutex_init(&removals.mutex, NULL);

	obs_up = obs_startup("en-US", NULL, NULL);
	if (obs_up) {
		register_box();
		warm_up();
	} else {
		fprintf(stderr, "obs_startup failed, skipping\n");
	}

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(destroy_scene_with_items), cmocka_unit_test(destroy_nested_scene),
		cmocka_unit_test(destroy_group_with_items), cmocka_unit_test(destroy_empty_group),
		cmocka_unit_test(destroy_empty_scene),
	};
	int failed = cmocka_run_group_tests(tests, NULL, NULL);
	if (obs_up)
		obs_shutdown();
	pthread_mutex_destroy(&removals.mutex);
	return failed;
}
