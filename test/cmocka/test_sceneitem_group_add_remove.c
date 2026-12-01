/* Characterizes obs_sceneitem_group_add_item(group, item) and
 * obs_sceneitem_group_remove_item(group, item), which move an existing item
 * into a group or back out of it, on real scenes of a started libobs (no
 * graphics):
 *
 *   - a NULL group or item, or a group item that is not a group, does
 *     nothing;
 *   - an item that is not in the group's scene (in another scene, already in
 *     this group, in another group) is not added;
 *   - an item that contains the group (the group itself, or a scene that
 *     holds the group) is not added, with one warning that names both;
 *   - an added item leaves its scene and goes first in the group's list,
 *     keeping its transform values, which now count from the group: it is
 *     drawn where the group's transform puts its old place, not where it
 *     was (kept as in C, not endorsed); the group's other items stay where
 *     they were and the group grows around them all;
 *   - a removed item leaves the group and goes first in the scene's list,
 *     drawn where it was; the rest of the group stays where it was;
 *   - each move fires "refresh" once on the scene and nothing else: no
 *     "item_add" or "item_remove" on the scene or the group's scene, and the
 *     item keeps its one reference.
 *
 * Not pinned here: obs_sceneitem_group_remove_item() with an item that is not
 * in the group. The C moves it anyway; libobs returns (the item check of
 * obs-scene-item-order.c.h, an intentional difference listed in
 * rust/README.md), so Tier 1 and Tier 3 cover it. The active-child link that
 * follows a moved item is test_group_active_refs.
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

#define INPUT_ID "sceneitem_group_add_remove_input"
#define SKIP 77
#define MAX_EVENTS 8
#define MAX_ITEMS 8

/* The warnings libobs logged, and the last one. */
static int warnings;
static char last_warning[256];

static void count_warnings(int level, const char *format, va_list args, void *data)
{
	(void)data;
	if (level != LOG_WARNING)
		return;
	warnings++;
	vsnprintf(last_warning, sizeof(last_warning), format, args);
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "group add remove input";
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

/* The corners moved by a group's draw transform. */
static struct corners through(const struct matrix4 *draw, const struct corners *c)
{
	struct corners moved;
	for (int i = 0; i < 3; i++)
		vec3_transform(&moved.p[i], &c->p[i], draw);
	return moved;
}

static void assert_corners(const struct corners *actual, const struct corners *expected)
{
	for (int i = 0; i < 3; i++) {
		assert_near(actual->p[i].x, expected->p[i].x, 0.05f);
		assert_near(actual->p[i].y, expected->p[i].y, 0.05f);
	}
}

/* A scene [a, group of `count` items, b]; the group is turned and moved. */
struct fixture {
	obs_scene_t *scene;
	obs_scene_t *group_scene;
	obs_source_t *sources[5];
	obs_sceneitem_t *a;
	obs_sceneitem_t *b;
	obs_sceneitem_t *group;
	obs_sceneitem_t *inner[3];
};

static void make_fixture(struct fixture *f, const char *name, int count, float group_rot)
{
	memset(f, 0, sizeof(*f));
	f->scene = obs_scene_create(name);
	assert_non_null(f->scene);
	for (int i = 0; i < 5; i++) {
		char source_name[64];
		snprintf(source_name, sizeof(source_name), "%s-input-%d", name, i);
		f->sources[i] = new_input(source_name);
	}
	f->a = obs_scene_add(f->scene, f->sources[0]);
	assert_non_null(f->a);
	obs_sceneitem_t *move[3];
	for (int i = 0; i < count; i++) {
		obs_sceneitem_t *item = obs_scene_add(f->scene, f->sources[1 + i]);
		assert_non_null(item);
		struct vec2 pos = {10.0f + 30.0f * (float)i, 20.0f + 5.0f * (float)i};
		struct vec2 scale = {1.0f + (float)i, 2.0f};
		obs_sceneitem_set_pos(item, &pos);
		obs_sceneitem_set_scale(item, &scale);
		obs_sceneitem_set_rot(item, 15.0f * (float)i);
		obs_sceneitem_force_update_transform(item);
		f->inner[i] = item;
		move[i] = item;
	}
	f->b = obs_scene_add(f->scene, f->sources[4]);
	assert_non_null(f->b);
	struct vec2 pos = {200.0f, 120.0f};
	struct vec2 scale = {0.5f, 1.5f};
	obs_sceneitem_set_pos(f->b, &pos);
	obs_sceneitem_set_scale(f->b, &scale);
	obs_sceneitem_set_rot(f->b, 10.0f);
	obs_sceneitem_force_update_transform(f->b);

	char group_name[64];
	snprintf(group_name, sizeof(group_name), "%s-group", name);
	f->group = obs_scene_insert_group(f->scene, group_name, move, (size_t)count);
	assert_non_null(f->group);
	struct vec2 group_pos;
	obs_sceneitem_get_pos(f->group, &group_pos);
	group_pos.x += 7.0f;
	group_pos.y += 3.0f;
	obs_sceneitem_set_pos(f->group, &group_pos);
	obs_sceneitem_set_rot(f->group, group_rot);
	obs_sceneitem_force_update_transform(f->group);
	f->group_scene = obs_sceneitem_group_get_scene(f->group);
	assert_non_null(f->group_scene);

	assert_list(f->scene, 3, f->a, f->group, f->b);
	assert_int_equal(list_of(f->group_scene).count, count);
}

static void free_fixture(struct fixture *f)
{
	for (int i = 0; i < 5; i++)
		obs_source_release(f->sources[i]);
	obs_scene_release(f->scene);
	drain();
}

/* Exactly one "refresh" on the scene; nothing on the group's scene. */
static void assert_refreshed_once(const struct watch *scene, const struct watch *group_scene)
{
	assert_int_equal(scene->count, 1);
	assert_int_equal(scene->events[0].kind, EVENT_REFRESH);
	assert_ptr_equal(scene->events[0].scene, scene->scene);
	assert_int_equal(group_scene->count, 0);
}

/* The refused calls leave both lists, the signals and the logs alone. */
static void refused_calls(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "refused", 2, 30.0f);
	obs_scene_t *other = obs_scene_create("refused-other");
	assert_non_null(other);
	obs_sceneitem_t *elsewhere = obs_scene_add(other, f.sources[0]);
	assert_non_null(elsewhere);
	obs_sceneitem_t *second = obs_scene_add_group(f.scene, "refused-second-group");
	assert_non_null(second);
	obs_sceneitem_t *in_second = obs_scene_add(obs_sceneitem_group_get_scene(second), f.sources[3]);
	assert_non_null(in_second);
	struct corners b_before = on_canvas(NULL, f.b);

	struct watch w, wg;
	watch_scene(&w, f.scene);
	watch_scene(&wg, f.group_scene);
	warnings = 0;
	obs_sceneitem_group_add_item(NULL, f.b);
	obs_sceneitem_group_add_item(f.group, NULL);
	obs_sceneitem_group_add_item(f.a, f.b);
	obs_sceneitem_group_add_item(f.group, elsewhere);
	obs_sceneitem_group_add_item(f.group, f.inner[0]);
	obs_sceneitem_group_add_item(f.group, in_second);
	obs_sceneitem_group_remove_item(NULL, f.inner[0]);
	obs_sceneitem_group_remove_item(f.group, NULL);
	obs_sceneitem_group_remove_item(f.a, f.inner[0]);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_int_equal(w.count, 0);
	assert_int_equal(wg.count, 0);
	assert_int_equal(warnings, 0);
	assert_list(f.scene, 4, f.a, f.group, f.b, second);
	assert_list(f.group_scene, 2, f.inner[0], f.inner[1]);
	assert_list(obs_sceneitem_group_get_scene(second), 1, in_second);
	assert_list(other, 1, elsewhere);
	struct corners b_after = on_canvas(NULL, f.b);
	assert_corners(&b_after, &b_before);
	assert_int_equal(os_atomic_load_long(&f.b->ref), 1);
	assert_int_equal(os_atomic_load_long(&f.inner[0]->ref), 1);

	obs_scene_release(other);
	free_fixture(&f);
}

/* An item that contains the group: the group itself, or a scene holding it.
 * One warning each, and nothing moves. */
static void refused_recursion(void **state)
{
	(void)state;
	obs_scene_t *a = obs_scene_create("recursion-A");
	obs_scene_t *b = obs_scene_create("recursion-B");
	assert_non_null(a);
	assert_non_null(b);
	obs_sceneitem_t *g_in_a = obs_scene_add_group(a, "recursion-G");
	assert_non_null(g_in_a);
	obs_sceneitem_t *a_in_b = obs_scene_add(b, obs_scene_get_source(a));
	obs_sceneitem_t *g_in_b = obs_scene_add(b, obs_sceneitem_get_source(g_in_a));
	assert_non_null(a_in_b);
	assert_non_null(g_in_b);
	assert_list(b, 2, a_in_b, g_in_b);

	struct watch w;
	watch_scene(&w, b);
	warnings = 0;
	obs_sceneitem_group_add_item(g_in_b, a_in_b);
	assert_int_equal(warnings, 1);
	assert_string_equal(last_warning, "Not adding 'recursion-A' to group 'recursion-G': it contains the group");
	obs_sceneitem_group_add_item(g_in_b, g_in_b);
	assert_int_equal(warnings, 2);
	assert_string_equal(last_warning, "Not adding 'recursion-G' to group 'recursion-G': it contains the group");
	unwatch_scene(&w);

	assert_int_equal(w.count, 0);
	assert_list(b, 2, a_in_b, g_in_b);
	assert_int_equal(list_of(obs_sceneitem_group_get_scene(g_in_b)).count, 0);

	obs_scene_release(b);
	obs_scene_release(a);
	drain();
}

/* obs_sceneitem_group_add_item(): the item goes first in the group, drawn
 * where the group's transform puts its old place; the group's items stay put
 * and the group grows around all. */
static void add_item(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "add", 2, 30.0f);
	struct corners b_before = on_canvas(NULL, f.b);
	struct matrix4 group_draw;
	obs_sceneitem_get_draw_transform(f.group, &group_draw);
	struct corners b_expected = through(&group_draw, &b_before);
	struct corners g_before[2];
	for (int i = 0; i < 2; i++)
		g_before[i] = on_canvas(f.group, f.inner[i]);
	uint32_t width_before = obs_source_get_width(obs_sceneitem_get_source(f.group));

	struct watch w, wg;
	watch_scene(&w, f.scene);
	watch_scene(&wg, f.group_scene);
	warnings = 0;
	obs_sceneitem_group_add_item(f.group, f.b);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_refreshed_once(&w, &wg);
	assert_int_equal(warnings, 0);
	assert_list(f.scene, 2, f.a, f.group);
	assert_list(f.group_scene, 3, f.b, f.inner[0], f.inner[1]);
	assert_ptr_equal(obs_sceneitem_get_scene(f.b), f.group_scene);
	assert_ptr_equal(obs_sceneitem_get_group(f.scene, f.b), f.group);
	assert_int_equal(os_atomic_load_long(&f.b->ref), 1);

	struct corners b_after = on_canvas(f.group, f.b);
	assert_corners(&b_after, &b_expected);
	for (int i = 0; i < 2; i++) {
		struct corners g_after = on_canvas(f.group, f.inner[i]);
		assert_corners(&g_after, &g_before[i]);
	}
	/* b reaches well past the group's old right edge. */
	assert_true(obs_source_get_width(obs_sceneitem_get_source(f.group)) > width_before);

	free_fixture(&f);
}

/* obs_sceneitem_group_remove_item(): the item goes first in the scene, drawn
 * where it was; the rest of the group stays put. */
static void remove_item(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "remove", 3, 30.0f);
	struct corners before[3];
	for (int i = 0; i < 3; i++)
		before[i] = on_canvas(f.group, f.inner[i]);

	struct watch w, wg;
	watch_scene(&w, f.scene);
	watch_scene(&wg, f.group_scene);
	obs_sceneitem_group_remove_item(f.group, f.inner[1]);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_refreshed_once(&w, &wg);
	assert_list(f.scene, 4, f.inner[1], f.a, f.group, f.b);
	assert_list(f.group_scene, 2, f.inner[0], f.inner[2]);
	assert_ptr_equal(obs_sceneitem_get_scene(f.inner[1]), f.scene);
	assert_null(obs_sceneitem_get_group(f.scene, f.inner[1]));
	assert_int_equal(os_atomic_load_long(&f.inner[1]->ref), 1);

	struct corners moved = on_canvas(NULL, f.inner[1]);
	assert_corners(&moved, &before[1]);
	struct corners kept0 = on_canvas(f.group, f.inner[0]);
	struct corners kept2 = on_canvas(f.group, f.inner[2]);
	assert_corners(&kept0, &before[0]);
	assert_corners(&kept2, &before[2]);

	free_fixture(&f);
}

/* The group's last item out leaves an empty group in place. */
static void remove_last_item(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "remove-last", 1, 30.0f);
	struct corners before = on_canvas(f.group, f.inner[0]);

	struct watch w, wg;
	watch_scene(&w, f.scene);
	watch_scene(&wg, f.group_scene);
	obs_sceneitem_group_remove_item(f.group, f.inner[0]);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_refreshed_once(&w, &wg);
	assert_list(f.scene, 4, f.inner[0], f.a, f.group, f.b);
	assert_int_equal(list_of(f.group_scene).count, 0);
	struct corners after = on_canvas(NULL, f.inner[0]);
	assert_corners(&after, &before);

	free_fixture(&f);
}

/* Out and back in: the item ends first in the group, its place out of the
 * group moved once more by the group's transform. */
static void remove_then_add(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "round-trip", 2, 30.0f);
	struct corners before = on_canvas(f.group, f.inner[1]);

	obs_sceneitem_group_remove_item(f.group, f.inner[1]);
	struct corners out = on_canvas(NULL, f.inner[1]);
	assert_corners(&out, &before);
	struct matrix4 group_draw;
	obs_sceneitem_get_draw_transform(f.group, &group_draw);
	struct corners expected = through(&group_draw, &out);
	struct watch w, wg;
	watch_scene(&w, f.scene);
	watch_scene(&wg, f.group_scene);
	obs_sceneitem_group_add_item(f.group, f.inner[1]);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_refreshed_once(&w, &wg);
	assert_list(f.scene, 3, f.a, f.group, f.b);
	assert_list(f.group_scene, 2, f.inner[1], f.inner[0]);
	struct corners after = on_canvas(f.group, f.inner[1]);
	assert_corners(&after, &expected);

	free_fixture(&f);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(count_warnings, NULL);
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
		cmocka_unit_test(refused_calls), cmocka_unit_test(refused_recursion), cmocka_unit_test(add_item),
		cmocka_unit_test(remove_item),   cmocka_unit_test(remove_last_item),  cmocka_unit_test(remove_then_add),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
