/* Characterizes obs_sceneitem_remove(item), which takes an item out of its
 * scene, on real scenes of a started libobs (no graphics):
 *
 *   - a NULL item does nothing;
 *   - the item leaves its scene's list, gets its removed flag, and the
 *     scene's "item_remove" fires once, with the scene and the item, while
 *     the scene's video and audio mutexes are held;
 *   - the scene's reference to the item is released after both mutexes are
 *     free again: when that reference is the item's last one, the item is
 *     destroyed then (its visibility hotkeys are unregistered);
 *   - an item already removed is left alone: no second signal, no second
 *     release, no lock taken;
 *   - an item inside a group leaves the group's scene the same way.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_remove_input"
#define SKIP 77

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
	return "remove input";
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

/* What the "item_remove" handler and the first "hotkey_unregister" saw. */
struct watch {
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	int signals;
	obs_scene_t *signal_scene;
	obs_sceneitem_t *signal_item;
	bool signal_removed;
	bool signal_video_free;
	bool signal_audio_free;
	int destroys;
	bool destroy_video_free;
	bool destroy_audio_free;
};

static void on_item_remove(void *data, calldata_t *cd)
{
	struct watch *w = data;
	w->signals++;
	w->signal_scene = calldata_ptr(cd, "scene");
	w->signal_item = calldata_ptr(cd, "item");
	w->signal_removed = w->item->removed;
	probe_locks(w->scene, &w->signal_video_free, &w->signal_audio_free);
}

static void on_hotkey_unregister(void *data, calldata_t *cd)
{
	(void)cd;
	struct watch *w = data;
	if (w->destroys++ == 0)
		probe_locks(w->scene, &w->destroy_video_free, &w->destroy_audio_free);
}

static bool find_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	if (item == ((struct watch *)param)->item)
		((struct watch *)param)->signal_removed = false;
	return true;
}

/* Whether `item` is still in `scene`'s list. */
static bool listed(obs_scene_t *scene, obs_sceneitem_t *item)
{
	struct watch probe = {.item = item, .signal_removed = true};
	obs_scene_enum_items(scene, find_item, &probe);
	return !probe.signal_removed;
}

static void watch_scene(struct watch *w, obs_scene_t *scene, obs_sceneitem_t *item)
{
	w->scene = scene;
	w->item = item;
	signal_handler_connect(obs_source_get_signal_handler(obs_scene_get_source(scene)), "item_remove",
			       on_item_remove, w);
}

static void unwatch_scene(struct watch *w)
{
	signal_handler_disconnect(obs_source_get_signal_handler(obs_scene_get_source(w->scene)), "item_remove",
				  on_item_remove, w);
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

static void null_item_does_nothing(void **state)
{
	(void)state;
	obs_sceneitem_remove(NULL);
}

/* The item leaves the list and the signal fires once, under both mutexes;
 * the scene's reference goes. */
static void remove_signals_and_releases(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("remove-signals");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_t *other = obs_scene_add(scene, input);
	assert_non_null(other);
	obs_sceneitem_addref(item);
	assert_int_equal(refs(item), 2);

	struct watch w = {0};
	watch_scene(&w, scene, item);
	obs_sceneitem_remove(item);
	unwatch_scene(&w);

	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.signal_scene, scene);
	assert_ptr_equal(w.signal_item, item);
	assert_true(w.signal_removed);
	assert_false(w.signal_video_free);
	assert_false(w.signal_audio_free);
	assert_true(item->removed);
	assert_false(listed(scene, item));
	assert_true(listed(scene, other));
	assert_int_equal(refs(item), 1);

	bool video_free, audio_free;
	probe_locks(scene, &video_free, &audio_free);
	assert_true(video_free);
	assert_true(audio_free);

	obs_sceneitem_release(item);
	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* A second remove of a removed item: no signal, no release. */
static void removed_item_is_left_alone(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("remove-twice");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_addref(item);
	obs_sceneitem_remove(item);
	assert_int_equal(refs(item), 1);

	struct watch w = {0};
	watch_scene(&w, scene, item);
	obs_sceneitem_remove(item);
	obs_sceneitem_remove(item);
	unwatch_scene(&w);

	assert_int_equal(w.signals, 0);
	assert_int_equal(refs(item), 1);
	assert_true(item->removed);

	obs_sceneitem_release(item);
	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* When the scene held the item's last reference, the release destroys the
 * item after both mutexes are free: the item's visibility hotkeys (the scene
 * is not private) are unregistered then. */
static void last_release_runs_unlocked(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("remove-last");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	assert_int_equal(refs(item), 1);

	struct watch w = {0};
	watch_scene(&w, scene, item);
	signal_handler_connect(obs_get_signal_handler(), "hotkey_unregister", on_hotkey_unregister, &w);
	obs_sceneitem_remove(item);
	signal_handler_disconnect(obs_get_signal_handler(), "hotkey_unregister", on_hotkey_unregister, &w);
	unwatch_scene(&w);

	assert_int_equal(w.signals, 1);
	assert_false(w.signal_video_free);
	assert_false(w.signal_audio_free);
	assert_true(w.destroys > 0);
	assert_true(w.destroy_video_free);
	assert_true(w.destroy_audio_free);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* An item of a group leaves the group's scene; the outer scene keeps the
 * group. */
static void group_item_leaves_the_group(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("remove-group");
	assert_non_null(scene);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "remove-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(inner, input);
	assert_non_null(item);
	obs_sceneitem_addref(item);

	struct watch outer = {0};
	watch_scene(&outer, scene, group);
	struct watch w = {0};
	watch_scene(&w, inner, item);
	obs_sceneitem_remove(item);
	unwatch_scene(&w);
	unwatch_scene(&outer);

	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.signal_scene, inner);
	assert_ptr_equal(w.signal_item, item);
	assert_false(w.signal_video_free);
	assert_false(w.signal_audio_free);
	assert_int_equal(outer.signals, 0);
	assert_false(listed(inner, item));
	assert_true(listed(scene, group));
	assert_false(group->removed);
	assert_int_equal(refs(item), 1);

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
		cmocka_unit_test(null_item_does_nothing),      cmocka_unit_test(remove_signals_and_releases),
		cmocka_unit_test(removed_item_is_left_alone),  cmocka_unit_test(last_release_runs_unlocked),
		cmocka_unit_test(group_item_leaves_the_group),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
