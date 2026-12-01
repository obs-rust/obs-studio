/* Characterizes scene_enum_sources(), the enum_active_sources and
 * enum_all_sources callback of the scene and the group source types, on real
 * scenes of a started libobs (no graphics). The active walk is reached through
 * obs_source_enum_active_sources(), the all walk through the source type's
 * enum_all_sources, as obs_source_enum_full_tree() calls it:
 *
 *   - every item is walked once, in list order, and every callback gets the
 *     scene's (or group's) own source as the parent and the param as given;
 *     an empty scene calls nothing;
 *   - active walk: a running show transition is reported, else a running
 *     hide transition (running: transitioning_audio or transitioning_video),
 *     whatever the item's visibility; then the item's source, only when the
 *     item's active_refs is above zero (a hidden item's is zero); an idle
 *     transition is not reported;
 *   - all walk: the show transition when set, then the hide transition when
 *     set, then the item's source, always, running or not, visible or not;
 *   - while a callback runs, the current item holds one more reference and
 *     the scene's video and audio mutexes are held; afterwards the
 *     references are back and both mutexes are free;
 *   - the callback may remove the current item: the walk goes on with the
 *     next one, and the removed item stays alive until the walk lets go;
 *   - a group's source walks the group's own items, not the scene's, with
 *     the group's source as the parent; the scene's walk reports the group's
 *     source, not the group's items.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_enum_sources_input"
#define TRANSITION_ID "scene_enum_sources_transition"
#define SKIP 77
#define MAX_ITEMS 4
#define MAX_CALLS 16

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
	return "enum sources input";
}

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "enum sources transition";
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

/* A transition type registers only with an audio_render callback. */
static bool transition_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
				    size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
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

/* A scene with `count` items of distinct inputs, in order, and what the
 * callback saw, call by call. */
struct walk {
	obs_scene_t *scene;
	obs_sceneitem_t *items[MAX_ITEMS];
	obs_source_t *inputs[MAX_ITEMS];
	size_t count;
	/* Remove the item whose source is reported on this call (1-based); 0
	 * never. */
	int remove_at;
	int calls;
	obs_source_t *seen_parent[MAX_CALLS];
	obs_source_t *seen_child[MAX_CALLS];
	void *seen_param[MAX_CALLS];
	/* Each item's references during the call. */
	long seen_refs[MAX_CALLS][MAX_ITEMS];
	bool video_free[MAX_CALLS];
	bool audio_free[MAX_CALLS];
};

static void walk_cb(obs_source_t *parent, obs_source_t *child, void *param)
{
	struct walk *w = param;
	int i = w->calls++;
	if (i >= MAX_CALLS)
		return;
	w->seen_parent[i] = parent;
	w->seen_child[i] = child;
	w->seen_param[i] = param;
	for (size_t j = 0; j < w->count; j++)
		w->seen_refs[i][j] = refs(w->items[j]);
	probe_locks(w->scene, &w->video_free[i], &w->audio_free[i]);
	if (w->calls == w->remove_at) {
		for (size_t j = 0; j < w->count; j++) {
			if (w->inputs[j] == child)
				obs_sceneitem_remove(w->items[j]);
		}
	}
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

static obs_source_t *new_transition(const char *name)
{
	obs_source_t *transition = obs_source_create_private(TRANSITION_ID, name, NULL);
	assert_non_null(transition);
	assert_int_equal(obs_source_get_type(transition), OBS_SOURCE_TYPE_TRANSITION);
	return transition;
}

static obs_scene_t *new_scene(const char *name, struct walk *w, size_t count)
{
	obs_scene_t *scene = obs_scene_create(name);
	assert_non_null(scene);
	memset(w, 0, sizeof(*w));
	w->scene = scene;
	w->count = count;
	for (size_t i = 0; i < count; i++) {
		char buf[32];
		snprintf(buf, sizeof(buf), "input-%zu", i);
		w->inputs[i] = new_input(buf);
		w->items[i] = obs_scene_add(scene, w->inputs[i]);
		assert_non_null(w->items[i]);
	}
	return scene;
}

static void free_scene(struct walk *w)
{
	obs_scene_release(w->scene);
	for (size_t i = 0; i < w->count; i++)
		obs_source_release(w->inputs[i]);
	drain();
}

static void reset(struct walk *w)
{
	w->calls = 0;
	w->remove_at = 0;
}

static void walk_active(struct walk *w)
{
	reset(w);
	obs_source_enum_active_sources(obs_scene_get_source(w->scene), walk_cb, w);
}

static void walk_all(struct walk *w)
{
	reset(w);
	obs_source_t *source = obs_scene_get_source(w->scene);
	assert_non_null(source->info.enum_all_sources);
	source->info.enum_all_sources(source->context.data, walk_cb, w);
}

static void assert_call(struct walk *w, int i, obs_source_t *child)
{
	assert_true(i < w->calls);
	assert_ptr_equal(w->seen_parent[i], obs_scene_get_source(w->scene));
	assert_ptr_equal(w->seen_child[i], child);
	assert_ptr_equal(w->seen_param[i], w);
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

static void set_running(obs_source_t *transition, bool video, bool audio)
{
	os_atomic_store_bool(&transition->transitioning_video, video);
	os_atomic_store_bool(&transition->transitioning_audio, audio);
}

static void empty_scene_calls_nothing(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-empty", &w, 0);
	walk_active(&w);
	assert_int_equal(w.calls, 0);
	walk_all(&w);
	assert_int_equal(w.calls, 0);
	free_scene(&w);
}

/* Each item once, in list order, with the scene's source as the parent; the
 * current item holds one more reference and both scene mutexes are held. */
static void walks_items_in_order(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-order", &w, 3);

	for (int pass = 0; pass < 2; pass++) {
		if (pass == 0)
			walk_active(&w);
		else
			walk_all(&w);
		assert_int_equal(w.calls, 3);
		for (int i = 0; i < 3; i++) {
			assert_call(&w, i, w.inputs[i]);
			for (size_t j = 0; j < 3; j++)
				assert_int_equal(w.seen_refs[i][j], (size_t)i == j ? 2 : 1);
			assert_false(w.video_free[i]);
			assert_false(w.audio_free[i]);
		}
		assert_released(&w);
	}
	free_scene(&w);
}

/* A hidden item (active_refs 0) is left out of the active walk, not of the
 * all walk. */
static void active_walk_skips_inactive_items(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-hidden", &w, 3);
	assert_true(obs_sceneitem_set_visible(w.items[1], false));
	assert_int_equal(os_atomic_load_long(&w.items[1]->active_refs), 0);
	assert_int_equal(os_atomic_load_long(&w.items[0]->active_refs), 1);

	walk_active(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 0, w.inputs[0]);
	assert_call(&w, 1, w.inputs[2]);
	assert_released(&w);

	walk_all(&w);
	assert_int_equal(w.calls, 3);
	for (int i = 0; i < 3; i++)
		assert_call(&w, i, w.inputs[i]);
	assert_released(&w);
	free_scene(&w);
}

/* The active walk reports a running show transition, else a running hide
 * transition, then the source when the item is active. */
static void active_walk_reports_running_transition(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-transitions", &w, 2);
	obs_source_t *show = new_transition("show");
	obs_source_t *hide = new_transition("hide");
	obs_sceneitem_set_transition(w.items[0], true, show);
	obs_sceneitem_set_transition(w.items[0], false, hide);

	/* Both idle: only the sources. */
	walk_active(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 0, w.inputs[0]);
	assert_call(&w, 1, w.inputs[1]);

	/* The show transition running (video only): it, then the source. */
	set_running(show, true, false);
	walk_active(&w);
	assert_int_equal(w.calls, 3);
	assert_call(&w, 0, show);
	assert_call(&w, 1, w.inputs[0]);
	assert_call(&w, 2, w.inputs[1]);

	/* Both running: the show transition only. */
	set_running(hide, true, true);
	walk_active(&w);
	assert_int_equal(w.calls, 3);
	assert_call(&w, 0, show);
	assert_call(&w, 1, w.inputs[0]);

	/* The hide transition running (audio only). */
	set_running(show, false, false);
	set_running(hide, false, true);
	walk_active(&w);
	assert_int_equal(w.calls, 3);
	assert_call(&w, 0, hide);
	assert_call(&w, 1, w.inputs[0]);
	assert_call(&w, 2, w.inputs[1]);

	/* A hidden item: its running hide transition, not its source. */
	assert_true(obs_sceneitem_set_visible(w.items[0], false));
	walk_active(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 0, hide);
	assert_call(&w, 1, w.inputs[1]);

	/* A hidden item with a running show transition reports it too. */
	set_running(hide, false, false);
	set_running(show, true, true);
	walk_active(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 0, show);
	assert_call(&w, 1, w.inputs[1]);
	assert_released(&w);

	set_running(show, false, false);
	set_running(hide, false, false);
	obs_source_release(show);
	obs_source_release(hide);
	free_scene(&w);
}

/* The all walk: the show transition, the hide transition, then the source,
 * running or not, visible or not. */
static void all_walk_reports_every_transition(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-all", &w, 3);
	obs_source_t *show = new_transition("show");
	obs_source_t *hide = new_transition("hide");
	obs_sceneitem_set_transition(w.items[0], true, show);
	obs_sceneitem_set_transition(w.items[0], false, hide);
	obs_sceneitem_set_transition(w.items[1], false, hide);
	obs_sceneitem_set_transition(w.items[2], true, show);
	assert_true(obs_sceneitem_set_visible(w.items[2], false));

	for (int running = 0; running < 2; running++) {
		set_running(show, running, false);
		set_running(hide, false, running);
		walk_all(&w);
		assert_int_equal(w.calls, 7);
		assert_call(&w, 0, show);
		assert_call(&w, 1, hide);
		assert_call(&w, 2, w.inputs[0]);
		assert_call(&w, 3, hide);
		assert_call(&w, 4, w.inputs[1]);
		assert_call(&w, 5, show);
		assert_call(&w, 6, w.inputs[2]);
		assert_released(&w);
	}

	set_running(show, false, false);
	set_running(hide, false, false);
	obs_source_release(show);
	obs_source_release(hide);
	free_scene(&w);
}

/* The callback removes the current item: the walk goes on with the next one,
 * and the item stays alive (the walk's reference) until the walk lets go. */
static void removing_current_item_continues(void **state)
{
	(void)state;
	for (int pass = 0; pass < 2; pass++) {
		struct walk w;
		new_scene(pass ? "enum-sources-remove-all" : "enum-sources-remove-active", &w, 3);
		obs_sceneitem_t *removed = w.items[1];
		obs_source_t *inputs[3] = {w.inputs[0], w.inputs[1], w.inputs[2]};
		obs_sceneitem_addref(removed);

		reset(&w);
		w.remove_at = 2;
		if (pass == 0) {
			obs_source_enum_active_sources(obs_scene_get_source(w.scene), walk_cb, &w);
		} else {
			obs_source_t *source = obs_scene_get_source(w.scene);
			source->info.enum_all_sources(source->context.data, walk_cb, &w);
		}

		assert_int_equal(w.calls, 3);
		assert_call(&w, 0, inputs[0]);
		assert_call(&w, 1, inputs[1]);
		assert_call(&w, 2, inputs[2]);
		/* Ours, the walk's and the scene's at its own call; ours only
		 * from the next call on. */
		assert_int_equal(w.seen_refs[1][1], 3);
		assert_int_equal(w.seen_refs[2][1], 1);
		assert_int_equal(refs(removed), 1);
		assert_true(removed->removed);
		assert_ptr_equal(w.scene->first_item, w.items[0]);
		assert_ptr_equal(w.items[0]->next, w.items[2]);
		assert_null(w.items[2]->next);
		obs_sceneitem_release(removed);

		/* The next walk leaves it out. */
		w.items[1] = w.items[2];
		w.inputs[1] = inputs[2];
		w.count = 2;
		walk_all(&w);
		assert_int_equal(w.calls, 2);
		assert_call(&w, 0, inputs[0]);
		assert_call(&w, 1, inputs[2]);
		assert_released(&w);

		obs_scene_release(w.scene);
		for (size_t i = 0; i < 3; i++)
			obs_source_release(inputs[i]);
		drain();
	}
}

/* A group's source walks the group's items with the group's source as the
 * parent; the scene's walk reports the group's source only. */
static void group_walks_its_own_items(void **state)
{
	(void)state;
	struct walk w;
	new_scene("enum-sources-group", &w, 1);
	obs_sceneitem_t *group = obs_scene_add_group2(w.scene, "enum-sources-group-group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_source_t *input = new_input("inner");
	obs_sceneitem_t *child = obs_scene_add(inner, input);
	assert_non_null(child);
	obs_source_t *group_source = obs_sceneitem_get_source(group);

	walk_all(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 0, w.inputs[0]);
	assert_call(&w, 1, group_source);

	walk_active(&w);
	assert_int_equal(w.calls, 2);
	assert_call(&w, 1, group_source);

	struct walk g;
	memset(&g, 0, sizeof(g));
	g.scene = inner;
	g.items[0] = child;
	g.inputs[0] = input;
	g.count = 1;
	walk_active(&g);
	assert_int_equal(g.calls, 1);
	assert_call(&g, 0, input);
	assert_ptr_equal(g.seen_parent[0], group_source);
	assert_int_equal(g.seen_refs[0][0], 2);
	assert_false(g.video_free[0]);
	walk_all(&g);
	assert_int_equal(g.calls, 1);
	assert_call(&g, 0, input);
	assert_released(&g);

	obs_source_release(input);
	free_scene(&w);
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
	struct obs_source_info transition = {
		.id = TRANSITION_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = transition_name,
		.create = data_create,
		.destroy = data_destroy,
		.audio_render = transition_audio_render,
	};
	obs_register_source(&transition);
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
		cmocka_unit_test(empty_scene_calls_nothing),
		cmocka_unit_test(walks_items_in_order),
		cmocka_unit_test(active_walk_skips_inactive_items),
		cmocka_unit_test(active_walk_reports_running_transition),
		cmocka_unit_test(all_walk_reports_every_transition),
		cmocka_unit_test(removing_current_item_continues),
		cmocka_unit_test(group_walks_its_own_items),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
