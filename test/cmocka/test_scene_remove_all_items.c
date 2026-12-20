/* Characterization of remove_all_items() (libobs/obs-scenes-remove-all-items.c.h,
 * #7184), the walk that empties a scene: the scene and group types' destroy
 * runs it before freeing the scene, and scene_load() runs it before reading
 * the saved items. On real libobs (no graphics):
 *
 * - every item leaves the scene in list order ("item_remove" on the scene's
 *   source), each one while the scene's video and audio locks are held (a
 *   second thread cannot take either), and while no item has been released
 *   yet: every item's source, held only by its item, is still found by
 *   name;
 * - after the walk, outside the locks, each item is released, so a source
 *   nothing else holds is removed and destroyed;
 * - a group item is released with the rest, and the group's own scene is
 *   emptied the same way when the group is destroyed;
 * - a scene load over a scene with items empties it first, on the calling
 *   thread, before it returns;
 * - a scene with no items is destroyed without a signal.
 *
 * obs_startup() may fail without a display on Linux; the cases then skip. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <errno.h>
#include <stdio.h>
#include <string.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "test_scene_remove_all_items_box"
#define MAX_LOG 16
#define MAX_NAMES 8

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
/* What each item_remove saw                                                */

struct removal {
	char name[64];
	bool video_held;
	bool audio_held;
	/* Bit i: watched source i was still found by name. */
	unsigned found;
};

struct log {
	pthread_mutex_t mutex;
	struct removal entries[MAX_LOG];
	size_t count;
	/* The sources the walk must not release before it ends. */
	const char *names[MAX_NAMES];
	size_t name_count;
};

static struct log removals;

static void log_reset(void)
{
	pthread_mutex_lock(&removals.mutex);
	memset(removals.entries, 0, sizeof(removals.entries));
	removals.count = 0;
	removals.name_count = 0;
	pthread_mutex_unlock(&removals.mutex);
}

static void log_watch(const char *name)
{
	removals.names[removals.name_count++] = name;
}

struct trylock_probe {
	pthread_mutex_t *mutex;
	bool busy;
};

static void *trylock_thread(void *param)
{
	struct trylock_probe *probe = param;
	int ret = pthread_mutex_trylock(probe->mutex);
	probe->busy = ret == EBUSY;
	if (ret == 0)
		pthread_mutex_unlock(probe->mutex);
	return NULL;
}

/* Whether another thread finds `mutex` held. */
static bool held_elsewhere(pthread_mutex_t *mutex)
{
	struct trylock_probe probe = {mutex, false};
	pthread_t thread;
	if (pthread_create(&thread, NULL, trylock_thread, &probe) != 0)
		return false;
	pthread_join(thread, NULL);
	return probe.busy;
}

static bool source_found(const char *name)
{
	obs_source_t *source = obs_get_source_by_name(name);
	obs_source_release(source);
	return source != NULL;
}

static void on_item_remove(void *param, calldata_t *cd)
{
	(void)param;
	obs_scene_t *scene = calldata_ptr(cd, "scene");
	obs_sceneitem_t *item = calldata_ptr(cd, "item");

	struct removal entry = {0};
	snprintf(entry.name, sizeof(entry.name), "%s", obs_source_get_name(obs_sceneitem_get_source(item)));
	entry.video_held = held_elsewhere(&scene->video_mutex);
	entry.audio_held = held_elsewhere(&scene->audio_mutex);

	pthread_mutex_lock(&removals.mutex);
	for (size_t i = 0; i < removals.name_count; i++)
		if (source_found(removals.names[i]))
			entry.found |= 1u << i;
	if (removals.count < MAX_LOG)
		removals.entries[removals.count++] = entry;
	pthread_mutex_unlock(&removals.mutex);
}

static void watch_scene(obs_source_t *source)
{
	signal_handler_connect(obs_source_get_signal_handler(source), "item_remove", on_item_remove, NULL);
}

/* The entries must name `expected` in order, each seen under both locks
 * with the watched sources in `found[i]` (a bit mask) still found. */
static void assert_removals_found(const char *const *expected, const unsigned *found, size_t count)
{
	pthread_mutex_lock(&removals.mutex);
	assert_int_equal(removals.count, count);
	for (size_t i = 0; i < count; i++) {
		assert_string_equal(removals.entries[i].name, expected[i]);
		assert_true(removals.entries[i].video_held);
		assert_true(removals.entries[i].audio_held);
		assert_int_equal(removals.entries[i].found, found[i]);
	}
	pthread_mutex_unlock(&removals.mutex);
}

/* As above, with every watched source still found at each removal. */
static void assert_removals(const char *const *expected, size_t count)
{
	unsigned found[MAX_LOG];
	for (size_t i = 0; i < MAX_LOG; i++)
		found[i] = (1u << removals.name_count) - 1;
	assert_removals_found(expected, found, count);
}

/* A box held only by the item `scene` adds for it. */
static void add_box(obs_scene_t *scene, const char *name)
{
	obs_source_t *box = obs_source_create(BOX_ID, name, NULL, NULL);
	assert_non_null(obs_scene_add(scene, box));
	obs_source_release(box);
}

/* ------------------------------------------------------------------------ */
/* Cases                                                                     */

static void destroy_removes_then_releases(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	os_atomic_set_long(&destroyed, 0);

	obs_scene_t *scene = obs_scene_create_private("remove all destroy");
	const char *names[] = {"rai destroy a", "rai destroy b", "rai destroy c"};
	for (size_t i = 0; i < 3; i++) {
		add_box(scene, names[i]);
		log_watch(names[i]);
	}
	watch_scene(obs_scene_get_source(scene));

	obs_scene_release(scene);
	drain();

	assert_removals(names, 3);
	for (size_t i = 0; i < 3; i++)
		assert_false(source_found(names[i]));
	assert_int_equal(os_atomic_load_long(&destroyed), 3);
}

static void destroy_releases_group_with_items(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	os_atomic_set_long(&destroyed, 0);

	obs_scene_t *scene = obs_scene_create_private("remove all group");
	add_box(scene, "rai group top");
	add_box(scene, "rai group in 1");
	add_box(scene, "rai group in 2");

	obs_sceneitem_t *inside[2] = {obs_scene_find_source(scene, "rai group in 1"),
				      obs_scene_find_source(scene, "rai group in 2")};
	obs_sceneitem_t *group_item = obs_scene_insert_group(scene, "rai group", inside, 2);
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	assert_non_null(group);

	log_watch("rai group top");
	log_watch("rai group in 1");
	log_watch("rai group in 2");
	watch_scene(obs_scene_get_source(scene));
	watch_scene(obs_scene_get_source(group));

	/* The scene's own list order, bottom first. */
	const char *top_order[2];
	obs_sceneitem_t *item = scene->first_item;
	for (size_t i = 0; i < 2; i++) {
		assert_non_null(item);
		top_order[i] = obs_source_get_name(obs_sceneitem_get_source(item));
		item = item->next;
	}
	assert_null(item);
	char top0[64], top1[64];
	snprintf(top0, sizeof(top0), "%s", top_order[0]);
	snprintf(top1, sizeof(top1), "%s", top_order[1]);

	obs_scene_release(scene);
	drain();

	/* The scene's walk first; the group's scene is emptied when the
	 * group, released by its item, is destroyed. */
	const char *expected[] = {top0, top1, "rai group in 1", "rai group in 2"};
	/* Watched: top (bit 0), in 1 (bit 1), in 2 (bit 2). The top box is
	 * released at the end of the scene's walk; the group's walk still
	 * finds both of its boxes. */
	const unsigned found[] = {7, 7, 6, 6};
	assert_removals_found(expected, found, 4);
	assert_false(source_found("rai group top"));
	assert_false(source_found("rai group in 1"));
	assert_false(source_found("rai group in 2"));
	assert_int_equal(os_atomic_load_long(&destroyed), 3);
}

static void load_empties_scene_first(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	os_atomic_set_long(&destroyed, 0);

	obs_scene_t *scene = obs_scene_create_private("remove all load");
	const char *names[] = {"rai load a", "rai load b"};
	for (size_t i = 0; i < 2; i++) {
		add_box(scene, names[i]);
		log_watch(names[i]);
	}
	obs_source_t *source = obs_scene_get_source(scene);
	watch_scene(source);

	obs_data_t *settings = obs_data_create();
	obs_data_array_t *items = obs_data_array_create();
	obs_data_set_array(settings, "items", items);
	obs_data_array_release(items);
	obs_source_update(source, settings);
	obs_data_release(settings);

	obs_source_load(source);

	/* Emptied and released before obs_source_load() returns. */
	assert_removals(names, 2);
	assert_null(scene->first_item);
	for (size_t i = 0; i < 2; i++)
		assert_false(source_found(names[i]));

	obs_scene_release(scene);
	drain();
	assert_int_equal(os_atomic_load_long(&destroyed), 2);
	assert_removals(names, 2);
}

static void destroy_empty_scene(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_reset();
	obs_scene_t *scene = obs_scene_create_private("remove all empty");
	watch_scene(obs_scene_get_source(scene));
	obs_scene_release(scene);
	drain();
	assert_removals(NULL, 0);
}

int main(void)
{
	pthread_mutex_init(&removals.mutex, NULL);

	obs_up = obs_startup("en-US", NULL, NULL);
	if (obs_up)
		register_box();
	else
		fprintf(stderr, "obs_startup failed, skipping\n");

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(destroy_removes_then_releases),
		cmocka_unit_test(destroy_releases_group_with_items),
		cmocka_unit_test(load_empties_scene_first),
		cmocka_unit_test(destroy_empty_scene),
	};
	int failed = cmocka_run_group_tests(tests, NULL, NULL);
	if (obs_up)
		obs_shutdown();
	pthread_mutex_destroy(&removals.mutex);
	return failed;
}
