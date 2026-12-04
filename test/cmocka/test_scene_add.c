/* Characterizes obs_scene_add(scene, source), which puts a source into a
 * scene, on real scenes of a started libobs (no graphics):
 *
 *   - a NULL scene or a NULL source gives NULL and no "item_add";
 *   - otherwise the new item is returned: it holds the source, its parent is
 *     the scene, the scene holds its one reference, and it is last in the
 *     scene's list;
 *   - "item_add" fires once on the scene's own source, with the scene and the
 *     item, after the item is in the list and with the scene's video and
 *     audio mutexes free again; its calldata is a fixed 128-byte stack;
 *   - a scene added into itself, a scene added into a scene it holds, and a
 *     removed source give NULL and no signal;
 *   - an item added to a group's scene signals on the group's source only.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_add_input"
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
	return "add input";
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

struct find {
	obs_sceneitem_t *item;
	bool found;
	bool last;
};

static bool find_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct find *f = param;
	f->last = item == f->item;
	if (f->last)
		f->found = true;
	return true;
}

/* Whether `item` is in `scene`'s list, and whether it is the last one. */
static struct find lookup(obs_scene_t *scene, obs_sceneitem_t *item)
{
	struct find f = {.item = item};
	obs_scene_enum_items(scene, find_item, &f);
	return f;
}

static bool count_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	(void)item;
	++*(int *)param;
	return true;
}

static int count_items(obs_scene_t *scene)
{
	int count = 0;
	obs_scene_enum_items(scene, count_item, &count);
	return count;
}

/* What each "item_add" handler call saw. */
struct watch {
	obs_scene_t *scene;
	int signals;
	obs_scene_t *signal_scene;
	obs_sceneitem_t *signal_item;
	bool signal_listed;
	bool signal_last;
	bool signal_video_free;
	bool signal_audio_free;
	bool signal_fixed;
	size_t signal_capacity;
};

static void on_item_add(void *data, calldata_t *cd)
{
	struct watch *w = data;
	w->signals++;
	w->signal_scene = calldata_ptr(cd, "scene");
	w->signal_item = calldata_ptr(cd, "item");
	w->signal_fixed = cd->fixed;
	w->signal_capacity = cd->capacity;
	struct find f = lookup(w->scene, w->signal_item);
	w->signal_listed = f.found;
	w->signal_last = f.last;
	probe_locks(w->scene, &w->signal_video_free, &w->signal_audio_free);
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

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

static void null_scene_returns_null(void **state)
{
	(void)state;
	obs_source_t *input = new_input("input");
	assert_null(obs_scene_add(NULL, input));
	obs_source_release(input);
	drain();
}

static void null_source_returns_null(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-null-source");
	assert_non_null(scene);

	struct watch w;
	watch_scene(&w, scene);
	assert_null(obs_scene_add(scene, NULL));
	unwatch_scene(&w);

	assert_int_equal(w.signals, 0);
	assert_int_equal(count_items(scene), 0);

	obs_scene_release(scene);
	drain();
}

/* The returned item, and the one signal fired after it is listed, unlocked. */
static void add_returns_item_and_signals(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-signals");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	unwatch_scene(&w);

	assert_non_null(item);
	assert_ptr_equal(obs_sceneitem_get_source(item), input);
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);
	assert_int_equal(refs(item), 1);
	assert_false(item->removed);
	struct find f = lookup(scene, item);
	assert_true(f.found);
	assert_true(f.last);

	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.signal_scene, scene);
	assert_ptr_equal(w.signal_item, item);
	assert_true(w.signal_listed);
	assert_true(w.signal_last);
	assert_true(w.signal_video_free);
	assert_true(w.signal_audio_free);
	assert_true(w.signal_fixed);
	assert_int_equal(w.signal_capacity, 128);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* Each add appends and signals its own item; the same source may be added
 * twice. */
static void adds_append_in_order(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-order");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_source_t *other = new_input("other");

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *first = obs_scene_add(scene, input);
	assert_non_null(first);
	assert_ptr_equal(w.signal_item, first);
	obs_sceneitem_t *second = obs_scene_add(scene, other);
	assert_non_null(second);
	assert_ptr_equal(w.signal_item, second);
	assert_true(w.signal_last);
	obs_sceneitem_t *third = obs_scene_add(scene, input);
	assert_non_null(third);
	unwatch_scene(&w);

	assert_int_equal(w.signals, 3);
	assert_ptr_equal(w.signal_item, third);
	assert_true(w.signal_last);
	assert_true(first != third);
	assert_true(lookup(scene, first).found);
	assert_true(lookup(scene, second).found);
	assert_true(lookup(scene, third).last);
	assert_int_equal(count_items(scene), 3);

	obs_source_release(other);
	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* The recursion check: a scene into itself, or into a scene it holds. */
static void recursion_returns_null(void **state)
{
	(void)state;
	obs_scene_t *outer = obs_scene_create("add-outer");
	assert_non_null(outer);
	obs_scene_t *inner = obs_scene_create("add-inner");
	assert_non_null(inner);
	obs_sceneitem_t *nested = obs_scene_add(outer, obs_scene_get_source(inner));
	assert_non_null(nested);

	struct watch w;
	watch_scene(&w, outer);
	assert_null(obs_scene_add(outer, obs_scene_get_source(outer)));
	unwatch_scene(&w);
	assert_int_equal(w.signals, 0);

	watch_scene(&w, inner);
	assert_null(obs_scene_add(inner, obs_scene_get_source(outer)));
	unwatch_scene(&w);
	assert_int_equal(w.signals, 0);
	assert_true(lookup(outer, nested).last);
	assert_int_equal(count_items(outer), 1);
	assert_int_equal(count_items(inner), 0);

	obs_scene_release(inner);
	obs_scene_release(outer);
	drain();
}

static void removed_source_returns_null(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-removed");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_source_remove(input);

	struct watch w;
	watch_scene(&w, scene);
	assert_null(obs_scene_add(scene, input));
	unwatch_scene(&w);
	assert_int_equal(w.signals, 0);
	assert_int_equal(count_items(scene), 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* An item added to a group's scene: the signal goes to the group's source,
 * with the group's scene; the outer scene hears nothing. */
static void group_scene_signals_on_the_group(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-group");
	assert_non_null(scene);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "add-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_source_t *input = new_input("input");

	struct watch outer;
	watch_scene(&outer, scene);
	struct watch w;
	watch_scene(&w, inner);
	obs_sceneitem_t *item = obs_scene_add(inner, input);
	unwatch_scene(&w);
	unwatch_scene(&outer);

	assert_non_null(item);
	assert_ptr_equal(obs_sceneitem_get_scene(item), inner);
	assert_int_equal(w.signals, 1);
	assert_ptr_equal(w.signal_scene, inner);
	assert_ptr_equal(w.signal_item, item);
	assert_true(w.signal_listed);
	assert_int_equal(outer.signals, 0);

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
		cmocka_unit_test(null_scene_returns_null),          cmocka_unit_test(null_source_returns_null),
		cmocka_unit_test(add_returns_item_and_signals),     cmocka_unit_test(adds_append_in_order),
		cmocka_unit_test(recursion_returns_null),           cmocka_unit_test(removed_source_returns_null),
		cmocka_unit_test(group_scene_signals_on_the_group),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
