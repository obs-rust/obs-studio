/* Characterizes obs_scene_enum_items(scene, callback, param), the scene walk
 * the frontend's lists, scripts and plugins use, on real scenes of a started
 * libobs (no graphics). test_scene_enum_items_removal pins what happens when
 * the callback removes or moves items; this test pins the rest:
 *
 *   - a NULL scene or a NULL callback returns without calling anything and
 *     leaves the scene's items and their references as they were;
 *   - an empty scene never calls the callback;
 *   - every item of the scene is passed once, in list order, with the scene
 *     and the param as given;
 *   - a callback returning false stops the walk after that item;
 *   - the items of a group's scene are not visited, only the group's item;
 *   - while the callback runs, every item of the scene holds one more
 *     reference (the walk's snapshot) and the scene's video and audio mutexes
 *     are held; afterwards every reference is released and both mutexes are
 *     free.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_enum_items_input"
#define SKIP 77
#define MAX_VISITS 8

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
	return "enum input";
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

static long refs(obs_sceneitem_t *item)
{
	return os_atomic_load_long(&item->ref);
}

/* Whether another thread can take the scene's video and audio mutexes right
 * now (both are recursive, so the calling thread always could). */
struct probe {
	obs_scene_t *scene;
	bool video_free;
	bool audio_free;
};

static void *probe_thread(void *data)
{
	struct probe *p = data;
	p->video_free = pthread_mutex_trylock(&p->scene->video_mutex) == 0;
	if (p->video_free)
		pthread_mutex_unlock(&p->scene->video_mutex);
	p->audio_free = pthread_mutex_trylock(&p->scene->audio_mutex) == 0;
	if (p->audio_free)
		pthread_mutex_unlock(&p->scene->audio_mutex);
	return NULL;
}

static void probe_locks(obs_scene_t *scene, bool *video_free, bool *audio_free)
{
	struct probe p = {.scene = scene};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, probe_thread, &p), 0);
	assert_int_equal(pthread_join(thread, NULL), 0);
	*video_free = p.video_free;
	*audio_free = p.audio_free;
}

/* What the callback saw, call by call. */
struct walk {
	obs_scene_t *scene;
	/* The items the scene holds, in list order, to read their references. */
	obs_sceneitem_t *items[MAX_VISITS];
	size_t count;
	/* Return false on this visit (1-based); 0 never. */
	int stop_at;
	int visits;
	obs_scene_t *seen_scene[MAX_VISITS];
	obs_sceneitem_t *seen_item[MAX_VISITS];
	void *seen_param[MAX_VISITS];
	/* Each item's references during the visit. */
	long seen_refs[MAX_VISITS][MAX_VISITS];
	bool video_free[MAX_VISITS];
	bool audio_free[MAX_VISITS];
};

static bool walk_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	struct walk *w = param;
	int i = w->visits++;
	if (i >= MAX_VISITS)
		return false;
	w->seen_scene[i] = scene;
	w->seen_item[i] = item;
	w->seen_param[i] = param;
	for (size_t j = 0; j < w->count; j++)
		w->seen_refs[i][j] = refs(w->items[j]);
	probe_locks(w->scene, &w->video_free[i], &w->audio_free[i]);
	return w->visits != w->stop_at;
}

static bool never_cb(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	(void)item;
	++*(int *)param;
	return true;
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

/* A scene holding `count` items of distinct inputs, in order. */
static obs_scene_t *new_scene(const char *name, struct walk *w, size_t count)
{
	obs_scene_t *scene = obs_scene_create(name);
	assert_non_null(scene);
	memset(w, 0, sizeof(*w));
	w->scene = scene;
	w->count = count;
	for (size_t i = 0; i < count; i++) {
		char input_name_buf[32];
		snprintf(input_name_buf, sizeof(input_name_buf), "input-%zu", i);
		obs_source_t *input = new_input(input_name_buf);
		w->items[i] = obs_scene_add(scene, input);
		assert_non_null(w->items[i]);
		obs_source_release(input);
	}
	return scene;
}

static void assert_released(struct walk *w)
{
	for (size_t j = 0; j < w->count; j++)
		assert_int_equal(refs(w->items[j]), 1);
	bool video_free = false;
	bool audio_free = false;
	probe_locks(w->scene, &video_free, &audio_free);
	assert_true(video_free);
	assert_true(audio_free);
}

static void null_scene_calls_nothing(void **state)
{
	(void)state;
	int calls = 0;
	obs_scene_enum_items(NULL, never_cb, &calls);
	assert_int_equal(calls, 0);
}

static void null_callback_calls_nothing(void **state)
{
	(void)state;
	struct walk w;
	obs_scene_t *scene = new_scene("enum-null-callback", &w, 2);

	obs_scene_enum_items(scene, NULL, &w);

	assert_released(&w);
	assert_ptr_equal(scene->first_item, w.items[0]);
	assert_ptr_equal(w.items[0]->next, w.items[1]);
	assert_null(w.items[1]->next);
	obs_scene_release(scene);
	drain();
}

static void empty_scene_calls_nothing(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("enum-empty");
	assert_non_null(scene);
	int calls = 0;
	obs_scene_enum_items(scene, never_cb, &calls);
	assert_int_equal(calls, 0);
	obs_scene_release(scene);
	drain();
}

/* Each item once, in list order, with the scene and the param; the snapshot
 * holds every item while the callback runs, under the scene's lock. */
static void visits_every_item_in_order(void **state)
{
	(void)state;
	struct walk w;
	obs_scene_t *scene = new_scene("enum-order", &w, 3);

	obs_scene_enum_items(scene, walk_cb, &w);

	assert_int_equal(w.visits, 3);
	for (int i = 0; i < 3; i++) {
		assert_ptr_equal(w.seen_scene[i], scene);
		assert_ptr_equal(w.seen_item[i], w.items[i]);
		assert_ptr_equal(w.seen_param[i], &w);
		for (size_t j = 0; j < 3; j++)
			assert_int_equal(w.seen_refs[i][j], 2);
		assert_false(w.video_free[i]);
		assert_false(w.audio_free[i]);
	}
	assert_released(&w);
	obs_scene_release(scene);
	drain();
}

/* false stops the walk after that item; every reference is still released. */
static void false_stops_the_walk(void **state)
{
	(void)state;
	struct walk w;
	obs_scene_t *scene = new_scene("enum-stop", &w, 4);
	w.stop_at = 2;

	obs_scene_enum_items(scene, walk_cb, &w);

	assert_int_equal(w.visits, 2);
	assert_ptr_equal(w.seen_item[0], w.items[0]);
	assert_ptr_equal(w.seen_item[1], w.items[1]);
	assert_released(&w);

	/* Stopping at the first item. */
	w.visits = 0;
	w.stop_at = 1;
	obs_scene_enum_items(scene, walk_cb, &w);
	assert_int_equal(w.visits, 1);
	assert_ptr_equal(w.seen_item[0], w.items[0]);
	assert_released(&w);
	obs_scene_release(scene);
	drain();
}

/* The walk does not descend into a group: its item is visited, its scene's
 * items are not. Walking the group's scene visits those. */
static void group_items_not_visited(void **state)
{
	(void)state;
	struct walk w;
	obs_scene_t *scene = new_scene("enum-group", &w, 1);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "enum-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_source_t *input = new_input("inner");
	obs_sceneitem_t *child = obs_scene_add(inner, input);
	assert_non_null(child);
	obs_source_release(input);
	w.items[w.count++] = group;

	obs_scene_enum_items(scene, walk_cb, &w);

	assert_int_equal(w.visits, 2);
	assert_ptr_equal(w.seen_item[0], w.items[0]);
	assert_ptr_equal(w.seen_item[1], group);
	assert_released(&w);
	assert_int_equal(refs(child), 1);

	struct walk g;
	memset(&g, 0, sizeof(g));
	g.scene = inner;
	g.items[0] = child;
	g.count = 1;
	obs_scene_enum_items(inner, walk_cb, &g);
	assert_int_equal(g.visits, 1);
	assert_ptr_equal(g.seen_scene[0], inner);
	assert_ptr_equal(g.seen_item[0], child);
	assert_int_equal(g.seen_refs[0][0], 2);
	assert_false(g.video_free[0]);
	assert_released(&g);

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
		cmocka_unit_test(null_scene_calls_nothing),  cmocka_unit_test(null_callback_calls_nothing),
		cmocka_unit_test(empty_scene_calls_nothing), cmocka_unit_test(visits_every_item_in_order),
		cmocka_unit_test(false_stops_the_walk),      cmocka_unit_test(group_items_not_visited),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
