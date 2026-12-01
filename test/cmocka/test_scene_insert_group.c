/* Characterizes obs_scene_insert_group(scene, name, items, count), which
 * creates a group in a scene and moves the given items into it, on real
 * scenes of a started libobs (no graphics):
 *
 *   - a NULL scene gives NULL, with or without items, and creates nothing;
 *   - an item of another scene, or an item that is a group, anywhere in the
 *     array, gives NULL before anything is created: no group source, nothing
 *     moved, no signal;
 *   - with no items (a NULL array, or a count of 0, whatever the array holds)
 *     the new group item, named `name`, with an empty scene of its own and
 *     held only by the scene, is last in the scene's list, and no signal
 *     fires;
 *   - with items, they move into the group's scene in the array's order
 *     (their parent is the group's scene), the group takes the place of the
 *     array's last item, every item keeps its one reference, and each is
 *     drawn where it was before;
 *   - one "item_add" fires on the scene, with the scene and the group, after
 *     the move (the scene and the group's scene list the new order); no
 *     "item_remove" or "refresh";
 *   - on a showing scene, a visible item's source stays shown once and a
 *     hidden one's stays hidden, through the grouping and after the scene
 *     stops showing (the active-child link follows the item).
 *
 * The hidden-group drift of the active-child link is test_group_active_refs.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <math.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_insert_group_input"
#define SKIP 77
#define MAX_EVENTS 8
#define MAX_ITEMS 8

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
	return "insert group input";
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

struct list {
	int count;
	obs_sceneitem_t *items[MAX_ITEMS];
};

static bool list_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct list *l = param;
	if (l->count < MAX_ITEMS)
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

static void assert_list(obs_scene_t *scene, int count, ...)
{
	struct list l = list_of(scene);
	assert_int_equal(l.count, count);
	va_list args;
	va_start(args, count);
	for (int i = 0; i < count; i++)
		assert_ptr_equal(l.items[i], va_arg(args, obs_sceneitem_t *));
	va_end(args);
}

enum event_kind {
	EVENT_ITEM_ADD = 1,
	EVENT_ITEM_REMOVE,
	EVENT_REFRESH,
};

/* What each "item_add", "item_remove" and "refresh" handler call saw. */
struct event {
	enum event_kind kind;
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	/* The watched scene's list, and the group's when the item is a group. */
	struct list listed;
	struct list group_listed;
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
		memset(e, 0, sizeof(*e));
		e->kind = kind;
		e->scene = calldata_ptr(cd, "scene");
		e->item = kind == EVENT_REFRESH ? NULL : calldata_ptr(cd, "item");
		e->listed = list_of(w->scene);
		if (e->item && obs_sceneitem_is_group(e->item))
			e->group_listed = list_of(obs_sceneitem_group_get_scene(e->item));
	}
	w->count++;
}

static void on_item_add(void *data, calldata_t *cd)
{
	on_signal(data, EVENT_ITEM_ADD, cd);
}

static void on_item_remove(void *data, calldata_t *cd)
{
	on_signal(data, EVENT_ITEM_REMOVE, cd);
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
	signal_handler_connect(handler, "item_remove", on_item_remove, w);
	signal_handler_connect(handler, "refresh", on_refresh, w);
}

static void unwatch_scene(struct watch *w)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(w->scene));
	signal_handler_disconnect(handler, "item_add", on_item_add, w);
	signal_handler_disconnect(handler, "item_remove", on_item_remove, w);
	signal_handler_disconnect(handler, "refresh", on_refresh, w);
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	return input;
}

/* No source of that name exists. */
static void assert_no_source(const char *name)
{
	obs_source_t *found = obs_get_source_by_name(name);
	if (found) {
		obs_source_release(found);
		fprintf(stderr, "a source '%s' was created\n", name);
		fail();
	}
}

/* A new group item in `scene`: named `name`, with a scene of its own holding
 * `count` items, held only by the scene. */
static obs_scene_t *assert_group(obs_scene_t *scene, obs_sceneitem_t *group, const char *name, int count)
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
	assert_int_equal(list_of(inner).count, count);
	return inner;
}

static void assert_near(float actual, float expected, float tolerance)
{
	if (fabsf(actual - expected) > tolerance) {
		fprintf(stderr, "expected %f, got %f\n", (double)expected, (double)actual);
		fail();
	}
}

/* Three corners of an item's box on the canvas: (0, 0), (1, 0), (0, 1) of
 * its box transform, through its group's draw transform when it is in one. */
struct corners {
	struct vec3 p[3];
};

static struct corners on_canvas(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	struct matrix4 box, draw;
	struct corners c;
	if (group)
		obs_sceneitem_force_update_transform(group);
	obs_sceneitem_force_update_transform(item);
	obs_sceneitem_get_box_transform(item, &box);
	if (group)
		obs_sceneitem_get_draw_transform(group, &draw);
	vec3_set(&c.p[0], 0.0f, 0.0f, 0.0f);
	vec3_set(&c.p[1], 1.0f, 0.0f, 0.0f);
	vec3_set(&c.p[2], 0.0f, 1.0f, 0.0f);
	for (int i = 0; i < 3; i++) {
		vec3_transform(&c.p[i], &c.p[i], &box);
		if (group)
			vec3_transform(&c.p[i], &c.p[i], &draw);
	}
	return c;
}

static void assert_corners(const struct corners *actual, const struct corners *expected)
{
	for (int i = 0; i < 3; i++) {
		assert_near(actual->p[i].x, expected->p[i].x, 0.05f);
		assert_near(actual->p[i].y, expected->p[i].y, 0.05f);
	}
}

/* A NULL scene: NULL, nothing created, the item left alone. */
static void null_scene_returns_null(void **state)
{
	(void)state;
	obs_scene_t *other = obs_scene_create("insert-null-other");
	assert_non_null(other);
	obs_source_t *input = new_input("insert-null-input");
	obs_sceneitem_t *item = obs_scene_add(other, input);
	assert_non_null(item);
	obs_sceneitem_t *items[] = {item};

	struct watch w;
	watch_scene(&w, other);
	assert_null(obs_scene_insert_group(NULL, "insert-null-1", NULL, 0));
	assert_null(obs_scene_insert_group(NULL, "insert-null-2", items, 0));
	assert_null(obs_scene_insert_group(NULL, "insert-null-3", items, 1));
	unwatch_scene(&w);

	assert_no_source("insert-null-1");
	assert_no_source("insert-null-2");
	assert_no_source("insert-null-3");
	assert_int_equal(w.count, 0);
	assert_list(other, 1, item);
	assert_int_equal(os_atomic_load_long(&item->ref), 1);

	obs_source_release(input);
	obs_scene_release(other);
	drain();
}

/* An item of another scene, or a group, first or last in the array: NULL,
 * no group source, nothing moved, no signal. */
static void refuses_foreign_items_and_groups(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-refuse");
	obs_scene_t *other = obs_scene_create("insert-refuse-other");
	assert_non_null(scene);
	assert_non_null(other);
	obs_source_t *input = new_input("insert-refuse-input");
	obs_sceneitem_t *mine = obs_scene_add(scene, input);
	obs_sceneitem_t *mine2 = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "insert-refuse-group");
	obs_sceneitem_t *foreign = obs_scene_add(other, input);
	assert_non_null(mine);
	assert_non_null(mine2);
	assert_non_null(group);
	assert_non_null(foreign);
	obs_sceneitem_t *in_group = obs_scene_add(obs_sceneitem_group_get_scene(group), input);
	assert_non_null(in_group);

	obs_sceneitem_t *arrays[][3] = {
		{mine, mine2, foreign}, {foreign, mine, mine2}, {mine, group, mine2},
		{group, mine, mine2},   {mine, mine2, group},   {mine, in_group, mine2},
	};
	struct watch w, wo, wg;
	watch_scene(&w, scene);
	watch_scene(&wo, other);
	watch_scene(&wg, obs_sceneitem_group_get_scene(group));
	for (size_t i = 0; i < sizeof(arrays) / sizeof(arrays[0]); i++)
		assert_null(obs_scene_insert_group(scene, "insert-refuse-new", arrays[i], 3));
	unwatch_scene(&wg);
	unwatch_scene(&wo);
	unwatch_scene(&w);

	assert_no_source("insert-refuse-new");
	assert_int_equal(w.count, 0);
	assert_int_equal(wo.count, 0);
	assert_int_equal(wg.count, 0);
	assert_list(scene, 3, mine, mine2, group);
	assert_list(other, 1, foreign);
	assert_list(obs_sceneitem_group_get_scene(group), 1, in_group);
	assert_int_equal(os_atomic_load_long(&mine->ref), 1);
	assert_int_equal(os_atomic_load_long(&foreign->ref), 1);

	obs_source_release(input);
	obs_scene_release(other);
	obs_scene_release(scene);
	drain();
}

/* No items: a NULL array, or a count of 0 (the array is not read, so even an
 * item of another scene in it is fine). An empty group last in the list and
 * no signal. */
static void without_items_appends_empty_group(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-empty");
	obs_scene_t *other = obs_scene_create("insert-empty-other");
	assert_non_null(scene);
	assert_non_null(other);
	obs_source_t *input = new_input("insert-empty-input");
	obs_sceneitem_t *first = obs_scene_add(scene, input);
	obs_sceneitem_t *foreign = obs_scene_add(other, input);
	assert_non_null(first);
	assert_non_null(foreign);
	obs_sceneitem_t *mine[] = {first};
	obs_sceneitem_t *theirs[] = {foreign};

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *a = obs_scene_insert_group(scene, "insert-empty-a", NULL, 0);
	obs_sceneitem_t *b = obs_scene_insert_group(scene, "insert-empty-b", mine, 0);
	obs_sceneitem_t *c = obs_scene_insert_group(scene, "insert-empty-c", theirs, 0);
	unwatch_scene(&w);

	assert_group(scene, a, "insert-empty-a", 0);
	assert_group(scene, b, "insert-empty-b", 0);
	assert_group(scene, c, "insert-empty-c", 0);
	assert_int_equal(w.count, 0);
	assert_list(scene, 4, first, a, b, c);
	assert_list(other, 1, foreign);
	assert_ptr_equal(obs_sceneitem_get_scene(first), scene);

	obs_source_release(input);
	obs_scene_release(other);
	obs_scene_release(scene);
	drain();
}

/* The items move into the group's scene in the array's order; the group
 * takes the place of the array's last item; one "item_add" after the move. */
static void moves_items_in_array_order(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-move");
	assert_non_null(scene);
	obs_source_t *input = new_input("insert-move-input");
	obs_sceneitem_t *w0 = obs_scene_add(scene, input);
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *x = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	obs_sceneitem_t *c = obs_scene_add(scene, input);
	obs_sceneitem_t *y = obs_scene_add(scene, input);
	assert_non_null(w0);
	assert_non_null(a);
	assert_non_null(x);
	assert_non_null(b);
	assert_non_null(c);
	assert_non_null(y);
	obs_sceneitem_t *items[] = {c, w0, a};

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "insert-move-g", items, 3);
	unwatch_scene(&w);

	obs_scene_t *inner = assert_group(scene, group, "insert-move-g", 3);
	assert_list(inner, 3, c, w0, a);
	for (int i = 0; i < 3; i++) {
		assert_ptr_equal(obs_sceneitem_get_scene(items[i]), inner);
		assert_ptr_equal(obs_sceneitem_get_group(scene, items[i]), group);
		assert_int_equal(os_atomic_load_long(&items[i]->ref), 1);
	}
	/* The group went in after `a`, the array's last item. */
	assert_list(scene, 4, group, x, b, y);

	assert_int_equal(w.count, 1);
	assert_int_equal(w.events[0].kind, EVENT_ITEM_ADD);
	assert_ptr_equal(w.events[0].scene, scene);
	assert_ptr_equal(w.events[0].item, group);
	assert_int_equal(w.events[0].listed.count, 4);
	assert_ptr_equal(w.events[0].listed.items[0], group);
	assert_int_equal(w.events[0].group_listed.count, 3);
	assert_ptr_equal(w.events[0].group_listed.items[0], c);
	assert_ptr_equal(w.events[0].group_listed.items[1], w0);
	assert_ptr_equal(w.events[0].group_listed.items[2], a);

	/* One item, in the middle: the group takes its place. */
	watch_scene(&w, scene);
	obs_sceneitem_t *one[] = {b};
	obs_sceneitem_t *single = obs_scene_insert_group(scene, "insert-move-one", one, 1);
	unwatch_scene(&w);
	obs_scene_t *single_scene = assert_group(scene, single, "insert-move-one", 1);
	assert_list(single_scene, 1, b);
	assert_list(scene, 4, group, x, single, y);
	assert_int_equal(w.count, 1);
	assert_int_equal(w.events[0].kind, EVENT_ITEM_ADD);
	assert_ptr_equal(w.events[0].item, single);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* Each moved item is drawn where it was; the group sits where its content
 * is. */
static void keeps_items_where_they_are_drawn(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-transform");
	assert_non_null(scene);
	obs_source_t *input = new_input("insert-transform-input");
	obs_sceneitem_t *items[3];
	struct corners before[3];
	for (int i = 0; i < 3; i++) {
		items[i] = obs_scene_add(scene, input);
		assert_non_null(items[i]);
		struct vec2 pos = {10.0f + 30.0f * (float)i, 20.0f + 5.0f * (float)i};
		struct vec2 scale = {1.0f + (float)i, 2.0f};
		obs_sceneitem_set_pos(items[i], &pos);
		obs_sceneitem_set_scale(items[i], &scale);
		obs_sceneitem_set_rot(items[i], 15.0f * (float)i);
		before[i] = on_canvas(NULL, items[i]);
	}

	obs_sceneitem_t *group = obs_scene_insert_group(scene, "insert-transform-g", items, 3);
	assert_group(scene, group, "insert-transform-g", 3);

	for (int i = 0; i < 3; i++) {
		struct corners after = on_canvas(group, items[i]);
		assert_corners(&after, &before[i]);
	}
	/* The group grew around its content. */
	assert_true(obs_source_get_width(obs_sceneitem_get_source(group)) > 64);
	assert_true(obs_source_get_height(obs_sceneitem_get_source(group)) > 48);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

static long show_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->show_refs);
}

/* On a showing scene a visible item's source stays shown once, a hidden
 * one's stays hidden, and both end at 0 when the scene stops showing. */
static void active_children_follow_the_items(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("insert-active");
	assert_non_null(scene);
	obs_source_t *shown = new_input("insert-active-shown");
	obs_source_t *hidden = new_input("insert-active-hidden");
	obs_sceneitem_t *a = obs_scene_add(scene, shown);
	obs_sceneitem_t *h = obs_scene_add(scene, hidden);
	assert_non_null(a);
	assert_non_null(h);
	obs_sceneitem_set_visible(h, false);

	obs_source_t *scene_source = obs_scene_get_source(scene);
	obs_source_inc_showing(scene_source);
	assert_int_equal(show_refs(shown), 1);
	assert_int_equal(show_refs(hidden), 0);

	obs_sceneitem_t *items[] = {a, h};
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "insert-active-g", items, 2);
	assert_group(scene, group, "insert-active-g", 2);
	assert_int_equal(show_refs(obs_sceneitem_get_source(group)), 1);
	assert_int_equal(show_refs(shown), 1);
	assert_int_equal(show_refs(hidden), 0);

	obs_source_dec_showing(scene_source);
	assert_int_equal(show_refs(obs_sceneitem_get_source(group)), 0);
	assert_int_equal(show_refs(shown), 0);
	assert_int_equal(show_refs(hidden), 0);

	obs_source_release(hidden);
	obs_source_release(shown);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	/* Transforms in canvas pixels, so no canvas size is needed. */
	obs_data_t *private_data = obs_get_private_data();
	obs_data_set_bool(private_data, "AbsoluteCoordinates", true);
	obs_data_release(private_data);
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
		cmocka_unit_test(null_scene_returns_null),           cmocka_unit_test(refuses_foreign_items_and_groups),
		cmocka_unit_test(without_items_appends_empty_group), cmocka_unit_test(moves_items_in_array_order),
		cmocka_unit_test(keeps_items_where_they_are_drawn),  cmocka_unit_test(active_children_follow_the_items),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
