/* Characterizes scene_create(), scene_getname() and group_getname(), the
 * create and get_name callbacks of the scene and the group source types
 * (#6291), on real scenes and groups of a started libobs (no graphics):
 *
 *   - the display names of the "scene" and "group" types are "Scene" and
 *     "Group";
 *   - a scene's record points at its source, is not a group, has no custom
 *     size, no stored size and no items;
 *   - a group (a source of type "group", however it is created) is a group
 *     with a custom size on and no stored size; a private scene is a scene;
 *   - the nine scene signals (item_add ... item_locked) are declared on the
 *     source's signal handler of a scene and of a group, so a handler
 *     connected to each is called when it is signalled;
 *   - both scene mutexes are recursive: a thread holding one takes it again;
 *   - absolute_coordinates is the core's private "AbsoluteCoordinates" at
 *     the scene's creation: later changes leave an existing scene as it is.
 *
 * test_scene_create pins the public constructors around it (their creation
 * signals, names and a scene's signals); this test pins what the callbacks
 * themselves decide, on scenes and groups.
 *
 * The mutex init failure paths (a log line and a NULL record) cannot be
 * reached on a real libobs; Tier 1 and Tier 3 cover them.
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

#define SKIP 77

static const char *const scene_signals[] = {
	"item_add",    "item_remove",   "reorder",        "refresh",     "item_visible",
	"item_select", "item_deselect", "item_transform", "item_locked",
};

#define SCENE_SIGNAL_COUNT (sizeof(scene_signals) / sizeof(scene_signals[0]))

static void quiet_log(int level, const char *format, va_list args, void *data)
{
	(void)level;
	(void)format;
	(void)args;
	(void)data;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static void set_absolute(bool set, bool value)
{
	obs_data_t *private_data = obs_get_private_data();
	assert_non_null(private_data);
	if (set)
		obs_data_set_bool(private_data, "AbsoluteCoordinates", value);
	else
		obs_data_erase(private_data, "AbsoluteCoordinates");
	obs_data_release(private_data);
}

static void display_names(void **state)
{
	(void)state;
	const char *scene = obs_source_get_display_name("scene");
	const char *group = obs_source_get_display_name("group");
	assert_non_null(scene);
	assert_non_null(group);
	assert_string_equal(scene, "Scene");
	assert_string_equal(group, "Group");
}

static void assert_fresh(obs_scene_t *scene, bool group)
{
	obs_source_t *source = obs_scene_get_source(scene);
	assert_non_null(source);
	assert_ptr_equal(scene->source, source);
	assert_ptr_equal(source->context.data, scene);
	assert_int_equal(scene->is_group, group);
	assert_int_equal(os_atomic_load_bool(&scene->custom_size), group);
	assert_int_equal(obs_scene_is_group(scene), group);
	assert_int_equal(os_atomic_load_long(&scene->cx), 0);
	assert_int_equal(os_atomic_load_long(&scene->cy), 0);
	assert_null(scene->first_item);
	assert_false(scene->absolute_coordinates);
}

static void scene_record_at_create(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("create scene");
	assert_non_null(scene);
	assert_fresh(scene, false);
	obs_scene_release(scene);

	obs_scene_t *priv = obs_scene_create_private("create private");
	assert_non_null(priv);
	assert_fresh(priv, false);
	obs_scene_release(priv);

	obs_source_t *source = obs_source_create("scene", "create scene source", NULL, NULL);
	assert_non_null(source);
	obs_scene_t *from_source = obs_scene_from_source(source);
	assert_non_null(from_source);
	assert_fresh(from_source, false);
	assert_null(obs_group_from_source(source));
	obs_source_release(source);
	drain();
}

static void group_record_at_create(void **state)
{
	(void)state;
	obs_source_t *source = obs_source_create("group", "create group", NULL, NULL);
	assert_non_null(source);
	obs_scene_t *group = obs_group_from_source(source);
	assert_non_null(group);
	assert_null(obs_scene_from_source(source));
	assert_fresh(group, true);
	obs_source_release(source);

	obs_source_t *priv = obs_source_create_private("group", "create private group", NULL);
	assert_non_null(priv);
	assert_non_null(obs_group_from_source(priv));
	assert_fresh(obs_group_from_source(priv), true);
	obs_source_release(priv);

	obs_scene_t *parent = obs_scene_create("create group parent");
	assert_non_null(parent);
	obs_sceneitem_t *item = obs_scene_add_group(parent, "create added group");
	assert_non_null(item);
	obs_scene_t *added = obs_sceneitem_group_get_scene(item);
	assert_non_null(added);
	assert_true(added->is_group);
	assert_true(os_atomic_load_bool(&added->custom_size));
	obs_scene_release(parent);
	drain();
}

static int calls[SCENE_SIGNAL_COUNT + 1];

static void count_signal(void *data, calldata_t *cd)
{
	(void)cd;
	calls[(size_t)data]++;
}

static void assert_signals_declared(obs_source_t *source)
{
	signal_handler_t *handler = obs_source_get_signal_handler(source);
	assert_non_null(handler);
	memset(calls, 0, sizeof(calls));

	for (size_t i = 0; i < SCENE_SIGNAL_COUNT; i++)
		signal_handler_connect(handler, scene_signals[i], count_signal, (void *)i);
	/* Not a scene signal: connecting to it is refused, so it is never
	 * called. */
	signal_handler_connect(handler, "item_unknown", count_signal, (void *)SCENE_SIGNAL_COUNT);

	for (size_t i = 0; i < SCENE_SIGNAL_COUNT; i++) {
		uint8_t stack[128];
		calldata_t cd;
		calldata_init_fixed(&cd, stack, sizeof(stack));
		signal_handler_signal(handler, scene_signals[i], &cd);
	}
	uint8_t stack[128];
	calldata_t cd;
	calldata_init_fixed(&cd, stack, sizeof(stack));
	signal_handler_signal(handler, "item_unknown", &cd);

	for (size_t i = 0; i < SCENE_SIGNAL_COUNT; i++) {
		if (calls[i] != 1) {
			fprintf(stderr, "signal %s called %d times\n", scene_signals[i], calls[i]);
			fail();
		}
	}
	assert_int_equal(calls[SCENE_SIGNAL_COUNT], 0);

	for (size_t i = 0; i < SCENE_SIGNAL_COUNT; i++)
		signal_handler_disconnect(handler, scene_signals[i], count_signal, (void *)i);
}

static void scene_signals_are_declared(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("create signals");
	assert_non_null(scene);
	assert_signals_declared(obs_scene_get_source(scene));
	obs_scene_release(scene);

	obs_source_t *group = obs_source_create("group", "create signals group", NULL, NULL);
	assert_non_null(group);
	assert_signals_declared(group);
	obs_source_release(group);
	drain();
}

static void assert_recursive(pthread_mutex_t *mutex)
{
	assert_int_equal(pthread_mutex_lock(mutex), 0);
	assert_int_equal(pthread_mutex_trylock(mutex), 0);
	assert_int_equal(pthread_mutex_unlock(mutex), 0);
	assert_int_equal(pthread_mutex_unlock(mutex), 0);
}

static void mutexes_are_recursive(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("create mutexes");
	assert_non_null(scene);
	assert_recursive(&scene->video_mutex);
	assert_recursive(&scene->audio_mutex);
	obs_scene_release(scene);

	obs_source_t *source = obs_source_create("group", "create mutexes group", NULL, NULL);
	assert_non_null(source);
	obs_scene_t *group = obs_group_from_source(source);
	assert_recursive(&group->video_mutex);
	assert_recursive(&group->audio_mutex);
	obs_source_release(source);
	drain();
}

static void absolute_coordinates_read_at_create(void **state)
{
	(void)state;
	set_absolute(true, true);
	obs_scene_t *on = obs_scene_create("create absolute on");
	assert_non_null(on);
	assert_true(on->absolute_coordinates);
	obs_source_t *group_source = obs_source_create("group", "create absolute group", NULL, NULL);
	assert_non_null(group_source);
	obs_scene_t *group = obs_group_from_source(group_source);
	assert_true(group->absolute_coordinates);

	set_absolute(true, false);
	obs_scene_t *off = obs_scene_create("create absolute off");
	assert_non_null(off);
	assert_false(off->absolute_coordinates);
	/* Read at creation: the scenes made before keep their value. */
	assert_true(on->absolute_coordinates);
	assert_true(group->absolute_coordinates);

	set_absolute(true, true);
	assert_false(off->absolute_coordinates);

	set_absolute(false, false);
	obs_scene_t *unset = obs_scene_create("create absolute unset");
	assert_non_null(unset);
	assert_false(unset->absolute_coordinates);

	obs_scene_release(unset);
	obs_scene_release(off);
	obs_source_release(group_source);
	obs_scene_release(on);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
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
		cmocka_unit_test(display_names),          cmocka_unit_test(scene_record_at_create),
		cmocka_unit_test(group_record_at_create), cmocka_unit_test(scene_signals_are_declared),
		cmocka_unit_test(mutexes_are_recursive),  cmocka_unit_test(absolute_coordinates_read_at_create),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
