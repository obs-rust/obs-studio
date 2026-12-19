/* Characterizes the check obs_scene_reorder_items2() runs first
 * (sceneitems_check2() over build_current_order_info(), #7224), on real
 * scenes of a started libobs (no graphics). The check builds the scene's
 * current (group, item) pairs and refuses an order that is exactly them:
 *
 *   - the current pairs list each top-level item in list order, and a group
 *     item's own items, as (group, item), directly after the group and
 *     before the next top-level item: that order gives false with no
 *     "reorder" signal, while the same pairs with the group's items moved
 *     after the next top-level item give true and one "reorder";
 *   - an empty group gives only its own pair;
 *   - the walk reads a group's items under the group scene's lock, taken
 *     after the scene's own: with the group scene's video mutex held by the
 *     test, the call waits with the scene locked, and finishes once the
 *     group scene is free; both are free after it.
 *
 * test_scene_reorder_items2 covers the rest of obs_scene_reorder_items2().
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

#define INPUT_ID "scene_reorder_check_input"
#define SKIP 77

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "reorder check input";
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

static void on_reorder(void *data, calldata_t *cd)
{
	(void)cd;
	int *count = data;
	(*count)++;
}

static void watch(obs_scene_t *scene, int *count)
{
	*count = 0;
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(handler, "reorder", on_reorder, count);
}

static void unwatch(obs_scene_t *scene, int *count)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_disconnect(handler, "reorder", on_reorder, count);
}

/* obs_scene_reorder_items2(), and how many "reorder" signals it sent. */
static bool reorder(obs_scene_t *scene, struct obs_sceneitem_order_info *order, size_t size, int *signals)
{
	watch(scene, signals);
	bool result = obs_scene_reorder_items2(scene, order, size);
	unwatch(scene, signals);
	return result;
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

/* Whether another thread can take the mutex right now (the scene mutexes are
 * recursive, so the calling thread always could). */
static void *trylock_thread(void *data)
{
	pthread_mutex_t *mutex = data;
	if (pthread_mutex_trylock(mutex) != 0)
		return NULL;
	pthread_mutex_unlock(mutex);
	return mutex;
}

static bool mutex_free(pthread_mutex_t *mutex)
{
	pthread_t thread;
	void *result = NULL;
	assert_int_equal(pthread_create(&thread, NULL, trylock_thread, mutex), 0);
	assert_int_equal(pthread_join(thread, &result), 0);
	return result != NULL;
}

/* A group in the middle: its items follow it in the current pairs. */
static void group_items_follow_the_group(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder-check-middle");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder-check-middle-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "reorder-check-middle-g");
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	assert_non_null(a);
	assert_non_null(group);
	assert_non_null(b);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	obs_sceneitem_t *g1 = obs_scene_add(inner, input);
	obs_sceneitem_t *g2 = obs_scene_add(inner, input);
	assert_non_null(g1);
	assert_non_null(g2);

	int signals;
	struct obs_sceneitem_order_info current[] = {{NULL, a}, {NULL, group}, {group, g1}, {group, g2}, {NULL, b}};
	assert_false(reorder(scene, current, 5, &signals));
	assert_int_equal(signals, 0);

	/* The group's items at the end are not the current pairs. */
	struct obs_sceneitem_order_info at_end[] = {{NULL, a}, {NULL, group}, {NULL, b}, {group, g1}, {group, g2}};
	assert_true(reorder(scene, at_end, 5, &signals));
	assert_int_equal(signals, 1);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* An empty group gives only its own pair. */
static void empty_group_gives_one_pair(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder-check-empty");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder-check-empty-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "reorder-check-empty-g");
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	assert_non_null(a);
	assert_non_null(group);
	assert_non_null(b);

	int signals;
	struct obs_sceneitem_order_info current[] = {{NULL, a}, {NULL, group}, {NULL, b}};
	assert_false(reorder(scene, current, 3, &signals));
	assert_int_equal(signals, 0);

	struct obs_sceneitem_order_info moved[] = {{NULL, a}, {NULL, b}, {NULL, group}};
	assert_true(reorder(scene, moved, 3, &signals));
	assert_int_equal(signals, 1);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

struct reorder_call {
	obs_scene_t *scene;
	struct obs_sceneitem_order_info *order;
	size_t size;
	volatile bool done;
	bool result;
};

static void *reorder_thread(void *data)
{
	struct reorder_call *call = data;
	call->result = obs_scene_reorder_items2(call->scene, call->order, call->size);
	os_atomic_set_bool(&call->done, true);
	return NULL;
}

/* The group's items are read under the group scene's lock, after the
 * scene's own. */
static void group_scene_locked_for_the_walk(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder-check-lock");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder-check-lock-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "reorder-check-lock-g");
	assert_non_null(a);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	obs_sceneitem_t *g1 = obs_scene_add(inner, input);
	assert_non_null(g1);

	struct obs_sceneitem_order_info current[] = {{NULL, a}, {NULL, group}, {group, g1}};
	struct reorder_call call = {.scene = scene, .order = current, .size = 3};

	pthread_mutex_lock(&inner->video_mutex);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, reorder_thread, &call), 0);
	/* It takes the scene's lock, then waits on the group scene's. */
	for (int i = 0; i < 2000 && mutex_free(&scene->video_mutex); i++)
		os_sleep_ms(1);
	assert_false(mutex_free(&scene->video_mutex));
	os_sleep_ms(100);
	assert_false(os_atomic_load_bool(&call.done));
	assert_false(mutex_free(&scene->video_mutex));
	pthread_mutex_unlock(&inner->video_mutex);

	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_true(call.done);
	assert_false(call.result);
	assert_true(mutex_free(&scene->video_mutex));
	assert_true(mutex_free(&scene->audio_mutex));
	assert_true(mutex_free(&inner->video_mutex));
	assert_true(mutex_free(&inner->audio_mutex));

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
		cmocka_unit_test(group_items_follow_the_group),
		cmocka_unit_test(empty_group_gives_one_pair),
		cmocka_unit_test(group_scene_locked_for_the_walk),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
