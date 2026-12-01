/* Characterizes obs_scene_add_group(scene, name), obs_scene_add_group2(scene,
 * name, signal) and obs_scene_insert_group2(scene, name, items, count,
 * signal), which create a group in a scene, on real scenes of a started
 * libobs (no graphics):
 *
 *   - a NULL scene gives NULL from all three, with or without items;
 *   - with no items (or a count of 0) the new group item, named `name` and
 *     with an empty scene of its own, is last in the scene's list, and no
 *     "item_add" fires; obs_scene_add_group() never fires "refresh", the
 *     other two fire it once on the scene's source, with the scene, after the
 *     group is listed, only when `signal` is true;
 *   - obs_scene_insert_group2() with items moves them, in the array's order,
 *     into the new group, which takes the place of the last of them in the
 *     scene; "item_add" fires once with the scene and the group, then
 *     "refresh" when `signal` is true;
 *   - an item of another scene, or an item that is a group, makes it give
 *     NULL with no group created, nothing moved and no signal.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_add_group_input"
#define SKIP 77
#define MAX_EVENTS 8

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
	return "add group input";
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

struct list {
	int count;
	obs_sceneitem_t *items[MAX_EVENTS];
};

static bool list_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct list *l = param;
	if (l->count < MAX_EVENTS)
		l->items[l->count] = item;
	l->count++;
	return true;
}

/* The scene's items, in order. */
static struct list list_of(obs_scene_t *scene)
{
	struct list l = {0};
	obs_scene_enum_items(scene, list_item, &l);
	return l;
}

enum event_kind {
	EVENT_ITEM_ADD = 1,
	EVENT_REFRESH,
};

/* What each "item_add" and "refresh" handler call saw, in order. */
struct event {
	enum event_kind kind;
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	/* The scene's list when the signal fired. */
	struct list listed;
};

struct watch {
	obs_scene_t *scene;
	int count;
	struct event events[MAX_EVENTS];
};

static void on_signal(struct watch *w, enum event_kind kind, calldata_t *cd)
{
	if (w->count < MAX_EVENTS) {
		struct event *e = &w->events[w->count];
		e->kind = kind;
		e->scene = calldata_ptr(cd, "scene");
		e->item = kind == EVENT_ITEM_ADD ? calldata_ptr(cd, "item") : NULL;
		e->listed = list_of(w->scene);
	}
	w->count++;
}

static void on_item_add(void *data, calldata_t *cd)
{
	on_signal(data, EVENT_ITEM_ADD, cd);
}

static void on_refresh(void *data, calldata_t *cd)
{
	on_signal(data, EVENT_REFRESH, cd);
}

static void watch_scene(struct watch *w, obs_scene_t *scene)
{
	memset(w, 0, sizeof(*w));
	w->scene = scene;
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(handler, "item_add", on_item_add, w);
	signal_handler_connect(handler, "refresh", on_refresh, w);
}

static void unwatch_scene(struct watch *w)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(w->scene));
	signal_handler_disconnect(handler, "item_add", on_item_add, w);
	signal_handler_disconnect(handler, "refresh", on_refresh, w);
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

/* A new group item in `scene`: named `name`, with an empty scene of its own,
 * held only by the scene. */
static void assert_empty_group(obs_scene_t *scene, obs_sceneitem_t *group, const char *name)
{
	assert_non_null(group);
	assert_true(obs_sceneitem_is_group(group));
	assert_ptr_equal(obs_sceneitem_get_scene(group), scene);
	obs_source_t *source = obs_sceneitem_get_source(group);
	assert_string_equal(obs_source_get_id(source), "group");
	assert_string_equal(obs_source_get_name(source), name);
	assert_int_equal(os_atomic_load_long(&group->ref), 1);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	assert_int_equal(list_of(inner).count, 0);
}

static void assert_refresh(const struct event *e, obs_scene_t *scene, obs_sceneitem_t *group)
{
	assert_int_equal(e->kind, EVENT_REFRESH);
	assert_ptr_equal(e->scene, scene);
	assert_true(e->listed.count > 0);
	assert_ptr_equal(e->listed.items[e->listed.count - 1], group);
}

static void null_scene_returns_null(void **state)
{
	(void)state;
	obs_scene_t *other = obs_scene_create("add-group-null-other");
	assert_non_null(other);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(other, input);
	assert_non_null(item);

	assert_null(obs_scene_add_group(NULL, "add-group-null-1"));
	assert_null(obs_scene_add_group2(NULL, "add-group-null-2", false));
	assert_null(obs_scene_add_group2(NULL, "add-group-null-3", true));
	assert_null(obs_scene_insert_group2(NULL, "add-group-null-4", NULL, 0, true));
	assert_null(obs_scene_insert_group2(NULL, "add-group-null-5", &item, 1, true));
	assert_null(obs_scene_insert_group2(NULL, "add-group-null-6", &item, 1, false));
	for (int i = 1; i <= 6; i++) {
		char name[32];
		snprintf(name, sizeof(name), "add-group-null-%d", i);
		obs_source_t *found = obs_get_source_by_name(name);
		assert_null(found);
	}
	assert_ptr_equal(obs_sceneitem_get_scene(item), other);
	assert_int_equal(list_of(other).count, 1);

	obs_source_release(input);
	obs_scene_release(other);
	drain();
}

/* obs_scene_add_group(): an empty group at the end, and no signal at all. */
static void add_group_appends_without_signals(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-group-plain");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *first = obs_scene_add(scene, input);
	assert_non_null(first);

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "add-group-plain-g");
	obs_sceneitem_t *second = obs_scene_add_group(scene, "add-group-plain-h");
	unwatch_scene(&w);

	assert_empty_group(scene, group, "add-group-plain-g");
	assert_empty_group(scene, second, "add-group-plain-h");
	assert_true(group != second);
	struct list l = list_of(scene);
	assert_int_equal(l.count, 3);
	assert_ptr_equal(l.items[0], first);
	assert_ptr_equal(l.items[1], group);
	assert_ptr_equal(l.items[2], second);
	assert_int_equal(w.count, 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* obs_scene_add_group2(): "refresh" only with `signal`, after the group is
 * listed; never "item_add". */
static void add_group2_refreshes_only_when_asked(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("add-group2");
	assert_non_null(scene);

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *quiet = obs_scene_add_group2(scene, "add-group2-quiet", false);
	unwatch_scene(&w);
	assert_empty_group(scene, quiet, "add-group2-quiet");
	assert_int_equal(w.count, 0);

	watch_scene(&w, scene);
	obs_sceneitem_t *loud = obs_scene_add_group2(scene, "add-group2-loud", true);
	unwatch_scene(&w);
	assert_empty_group(scene, loud, "add-group2-loud");
	assert_int_equal(w.count, 1);
	assert_refresh(&w.events[0], scene, loud);
	assert_int_equal(w.events[0].listed.count, 2);
	assert_ptr_equal(w.events[0].listed.items[0], quiet);

	obs_scene_release(scene);
	drain();
}

/* obs_scene_insert_group2() with no items, as a NULL array or a count of 0:
 * the same as obs_scene_add_group2(). */
static void insert_group2_without_items(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-group2-empty");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_t *items[] = {item};

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *a = obs_scene_insert_group2(scene, "insert-group2-empty-a", NULL, 0, false);
	obs_sceneitem_t *b = obs_scene_insert_group2(scene, "insert-group2-empty-b", items, 0, false);
	unwatch_scene(&w);
	assert_empty_group(scene, a, "insert-group2-empty-a");
	assert_empty_group(scene, b, "insert-group2-empty-b");
	assert_int_equal(w.count, 0);

	watch_scene(&w, scene);
	obs_sceneitem_t *c = obs_scene_insert_group2(scene, "insert-group2-empty-c", NULL, 0, true);
	obs_sceneitem_t *d = obs_scene_insert_group2(scene, "insert-group2-empty-d", items, 0, true);
	unwatch_scene(&w);
	assert_empty_group(scene, c, "insert-group2-empty-c");
	assert_empty_group(scene, d, "insert-group2-empty-d");
	assert_int_equal(w.count, 2);
	assert_refresh(&w.events[0], scene, c);
	assert_refresh(&w.events[1], scene, d);

	struct list l = list_of(scene);
	assert_int_equal(l.count, 5);
	assert_ptr_equal(l.items[0], item);
	assert_ptr_equal(l.items[1], a);
	assert_ptr_equal(l.items[2], b);
	assert_ptr_equal(l.items[3], c);
	assert_ptr_equal(l.items[4], d);
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* Items moved into the new group in the array's order; the group takes the
 * last one's place. "item_add" with the scene and the group, after the move,
 * then "refresh" when `signal` is true. */
static void insert_group2_moves_items(bool signal)
{
	obs_scene_t *scene = obs_scene_create(signal ? "insert-group2-move-loud" : "insert-group2-move-quiet");
	assert_non_null(scene);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *w0 = obs_scene_add(scene, input);
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *x = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	obs_sceneitem_t *y = obs_scene_add(scene, input);
	assert_non_null(w0);
	assert_non_null(a);
	assert_non_null(x);
	assert_non_null(b);
	assert_non_null(y);
	obs_sceneitem_t *items[] = {b, a};
	const char *name = signal ? "insert-group2-move-g-loud" : "insert-group2-move-g-quiet";

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *group = obs_scene_insert_group2(scene, name, items, 2, signal);
	unwatch_scene(&w);

	assert_non_null(group);
	assert_true(obs_sceneitem_is_group(group));
	assert_string_equal(obs_source_get_name(obs_sceneitem_get_source(group)), name);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	struct list in = list_of(inner);
	assert_int_equal(in.count, 2);
	assert_ptr_equal(in.items[0], b);
	assert_ptr_equal(in.items[1], a);
	assert_ptr_equal(obs_sceneitem_get_scene(a), inner);
	assert_ptr_equal(obs_sceneitem_get_scene(b), inner);
	assert_ptr_equal(obs_sceneitem_get_group(scene, a), group);
	assert_ptr_equal(obs_sceneitem_get_group(scene, b), group);

	/* The group went in after `a`, the array's last item. */
	struct list out = list_of(scene);
	assert_int_equal(out.count, 4);
	assert_ptr_equal(out.items[0], w0);
	assert_ptr_equal(out.items[1], group);
	assert_ptr_equal(out.items[2], x);
	assert_ptr_equal(out.items[3], y);

	assert_int_equal(w.count, signal ? 2 : 1);
	assert_int_equal(w.events[0].kind, EVENT_ITEM_ADD);
	assert_ptr_equal(w.events[0].scene, scene);
	assert_ptr_equal(w.events[0].item, group);
	assert_int_equal(w.events[0].listed.count, 4);
	assert_ptr_equal(w.events[0].listed.items[1], group);
	if (signal) {
		assert_int_equal(w.events[1].kind, EVENT_REFRESH);
		assert_ptr_equal(w.events[1].scene, scene);
		assert_int_equal(w.events[1].listed.count, 4);
		assert_ptr_equal(w.events[1].listed.items[1], group);
	}

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

static void insert_group2_moves_items_quiet(void **state)
{
	(void)state;
	insert_group2_moves_items(false);
}

static void insert_group2_moves_items_refresh(void **state)
{
	(void)state;
	insert_group2_moves_items(true);
}

/* An item of another scene, or a group, refuses the whole call: NULL, no
 * group source, nothing moved, no signal, `signal` or not. */
static void insert_group2_refuses(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-group2-refuse");
	assert_non_null(scene);
	obs_scene_t *other = obs_scene_create("insert-group2-refuse-other");
	assert_non_null(other);
	obs_source_t *input = new_input("input");
	obs_sceneitem_t *mine = obs_scene_add(scene, input);
	assert_non_null(mine);
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "insert-group2-refuse-group", false);
	assert_non_null(group);
	obs_sceneitem_t *foreign = obs_scene_add(other, input);
	assert_non_null(foreign);

	obs_sceneitem_t *with_foreign[] = {mine, foreign};
	obs_sceneitem_t *with_group[] = {group, mine};
	for (int s = 0; s < 2; s++) {
		struct watch w;
		struct watch wo;
		watch_scene(&w, scene);
		watch_scene(&wo, other);
		assert_null(obs_scene_insert_group2(scene, "insert-group2-refuse-a", with_foreign, 2, s != 0));
		assert_null(obs_scene_insert_group2(scene, "insert-group2-refuse-b", with_group, 2, s != 0));
		unwatch_scene(&wo);
		unwatch_scene(&w);
		assert_int_equal(w.count, 0);
		assert_int_equal(wo.count, 0);
	}
	assert_null(obs_get_source_by_name("insert-group2-refuse-a"));
	assert_null(obs_get_source_by_name("insert-group2-refuse-b"));

	struct list l = list_of(scene);
	assert_int_equal(l.count, 2);
	assert_ptr_equal(l.items[0], mine);
	assert_ptr_equal(l.items[1], group);
	assert_ptr_equal(obs_sceneitem_get_scene(mine), scene);
	assert_ptr_equal(obs_sceneitem_get_scene(foreign), other);
	assert_int_equal(list_of(obs_sceneitem_group_get_scene(group)).count, 0);

	obs_source_release(input);
	obs_scene_release(other);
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
		cmocka_unit_test(null_scene_returns_null),
		cmocka_unit_test(add_group_appends_without_signals),
		cmocka_unit_test(add_group2_refreshes_only_when_asked),
		cmocka_unit_test(insert_group2_without_items),
		cmocka_unit_test(insert_group2_moves_items_quiet),
		cmocka_unit_test(insert_group2_moves_items_refresh),
		cmocka_unit_test(insert_group2_refuses),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
