/* Characterizes obs_sceneitem_group_ungroup(item) and
 * obs_sceneitem_group_ungroup2(item, signal), which dissolve a group back
 * into its scene, on real scenes of a started libobs (no graphics):
 *
 *   - a NULL item, or an item that is not a group, does nothing, but
 *     through obs_sceneitem_group_ungroup2() an item that is not a group
 *     still gets "refresh" on its scene when `signal` is true;
 *   - the group's items come back to the scene, in the group's order, right
 *     where the group was, as new items of the same sources with the
 *     transform they had in the scene before they were grouped, their
 *     visibility and their lock;
 *   - "item_remove" fires once, with the scene and the group item, before
 *     anything moves; no "item_add" fires; the group item is gone and its
 *     source is destroyed;
 *   - an empty group just goes;
 *   - obs_sceneitem_group_ungroup2() fires "refresh" once on the scene, after
 *     the items are back, only when `signal` is true.
 *
 * Not pinned here: obs_sceneitem_group_ungroup2() with a NULL item, or one
 * with no scene. The C reads through it; libobs returns (the item check of
 * obs-scene-item-order.c.h, an intentional difference listed in
 * rust/README.md), so Tier 1 and Tier 3 cover it.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <math.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "sceneitem_group_ungroup_input"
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
	return "ungroup input";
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
		e->item = kind == EVENT_REFRESH ? NULL : calldata_ptr(cd, "item");
		e->listed = list_of(w->scene);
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

static void assert_near(float actual, float expected)
{
	if (fabsf(actual - expected) > 0.01f) {
		fprintf(stderr, "expected %f, got %f\n", (double)expected, (double)actual);
		fail();
	}
}

/* An item's transform in its scene. */
struct transform {
	struct vec2 pos;
	struct vec2 scale;
	float rot;
};

static struct transform transform_of(obs_sceneitem_t *item)
{
	struct transform t;
	obs_sceneitem_get_pos(item, &t.pos);
	obs_sceneitem_get_scale(item, &t.scale);
	t.rot = obs_sceneitem_get_rot(item);
	return t;
}

static void assert_transform(obs_sceneitem_t *item, const struct transform *expected)
{
	struct transform t = transform_of(item);
	assert_near(t.pos.x, expected->pos.x);
	assert_near(t.pos.y, expected->pos.y);
	assert_near(t.scale.x, expected->scale.x);
	assert_near(t.scale.y, expected->scale.y);
	assert_near(t.rot, expected->rot);
}

/* A scene [a, group of g1 g2 g3, b]. */
struct fixture {
	obs_scene_t *scene;
	obs_source_t *sources[5];
	obs_sceneitem_t *a;
	obs_sceneitem_t *b;
	obs_sceneitem_t *group;
	obs_sceneitem_t *inner[3];
	/* g1, g2, g3 in the scene before they were grouped. */
	struct transform before[3];
	char group_name[64];
};

static void make_fixture(struct fixture *f, const char *name, int count)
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
	for (int i = 0; i < count; i++) {
		obs_sceneitem_t *item = obs_scene_add(f->scene, f->sources[1 + i]);
		assert_non_null(item);
		struct vec2 pos = {10.0f + 30.0f * (float)i, 20.0f + 5.0f * (float)i};
		struct vec2 scale = {1.0f + (float)i, 2.0f};
		obs_sceneitem_set_pos(item, &pos);
		obs_sceneitem_set_scale(item, &scale);
		obs_sceneitem_set_rot(item, 15.0f * (float)i);
		obs_sceneitem_force_update_transform(item);
		f->before[i] = transform_of(item);
		f->inner[i] = item;
	}
	f->b = obs_scene_add(f->scene, f->sources[4]);
	assert_non_null(f->b);

	snprintf(f->group_name, sizeof(f->group_name), "%s-group", name);
	obs_sceneitem_t *move[3];
	for (int i = 0; i < count; i++)
		move[i] = f->inner[i];
	if (count) {
		f->group = obs_scene_insert_group(f->scene, f->group_name, move, (size_t)count);
	} else {
		f->group = obs_scene_add_group(f->scene, f->group_name);
		obs_sceneitem_set_order_position(f->group, 1);
	}
	assert_non_null(f->group);
	obs_sceneitem_force_update_transform(f->group);

	struct list l = list_of(f->scene);
	assert_int_equal(l.count, 3);
	assert_ptr_equal(l.items[0], f->a);
	assert_ptr_equal(l.items[1], f->group);
	assert_ptr_equal(l.items[2], f->b);
	assert_int_equal(list_of(obs_sceneitem_group_get_scene(f->group)).count, count);
}

static void free_fixture(struct fixture *f)
{
	for (int i = 0; i < 5; i++)
		obs_source_release(f->sources[i]);
	obs_scene_release(f->scene);
	drain();
	obs_source_t *group = obs_get_source_by_name(f->group_name);
	assert_null(group);
}

/* The scene after ungrouping: [a, g1', g2', g3', b], each new item of the
 * group item's source in order, with the transform from before the group. */
static void assert_ungrouped(struct fixture *f, int count)
{
	struct list l = list_of(f->scene);
	assert_int_equal(l.count, 2 + count);
	assert_ptr_equal(l.items[0], f->a);
	assert_ptr_equal(l.items[1 + count], f->b);
	for (int i = 0; i < count; i++) {
		obs_sceneitem_t *item = l.items[1 + i];
		assert_ptr_equal(obs_sceneitem_get_scene(item), f->scene);
		assert_ptr_equal(obs_sceneitem_get_source(item), f->sources[1 + i]);
		assert_false(obs_sceneitem_is_group(item));
		assert_true(item != f->inner[i]);
		assert_int_equal(os_atomic_load_long(&item->ref), 1);
		assert_transform(item, &f->before[i]);
	}
	/* The group item went with its last reference, and with it the group
	 * source. */
	drain();
	obs_source_t *group = obs_get_source_by_name(f->group_name);
	assert_null(group);
}

/* "item_remove" with the scene and the group, while the group is still
 * listed and nothing has moved. */
static void assert_item_remove(const struct event *e, struct fixture *f)
{
	assert_int_equal(e->kind, EVENT_ITEM_REMOVE);
	assert_ptr_equal(e->scene, f->scene);
	assert_ptr_equal(e->item, f->group);
	assert_int_equal(e->listed.count, 3);
	assert_ptr_equal(e->listed.items[0], f->a);
	assert_ptr_equal(e->listed.items[1], f->group);
	assert_ptr_equal(e->listed.items[2], f->b);
}

static void null_and_plain_items(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("ungroup-plain");
	assert_non_null(scene);
	obs_source_t *input = new_input("ungroup-plain-input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);

	struct watch w;
	watch_scene(&w, scene);
	obs_sceneitem_group_ungroup(NULL);
	obs_sceneitem_group_ungroup(item);
	obs_sceneitem_group_ungroup2(item, false);
	unwatch_scene(&w);
	assert_int_equal(w.count, 0);

	/* Not a group, but in a scene: still a "refresh" (kept as in C). */
	watch_scene(&w, scene);
	obs_sceneitem_group_ungroup2(item, true);
	unwatch_scene(&w);
	assert_int_equal(w.count, 1);
	assert_int_equal(w.events[0].kind, EVENT_REFRESH);
	assert_ptr_equal(w.events[0].scene, scene);

	struct list l = list_of(scene);
	assert_int_equal(l.count, 1);
	assert_ptr_equal(l.items[0], item);
	assert_ptr_equal(obs_sceneitem_get_scene(item), scene);
	assert_int_equal(os_atomic_load_long(&item->ref), 1);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* obs_sceneitem_group_ungroup(): the items come back in order where the
 * group was, keeping transform, visibility and lock; one "item_remove". */
static void ungroup_restores_items(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "ungroup-items", 3);
	obs_sceneitem_set_visible(f.inner[1], false);
	obs_sceneitem_set_locked(f.inner[2], true);

	struct watch w;
	watch_scene(&w, f.scene);
	obs_sceneitem_group_ungroup(f.group);
	unwatch_scene(&w);

	assert_int_equal(w.count, 1);
	assert_item_remove(&w.events[0], &f);
	assert_ungrouped(&f, 3);
	struct list l = list_of(f.scene);
	assert_true(obs_sceneitem_visible(l.items[1]));
	assert_false(obs_sceneitem_visible(l.items[2]));
	assert_true(obs_sceneitem_visible(l.items[3]));
	assert_false(obs_sceneitem_locked(l.items[1]));
	assert_false(obs_sceneitem_locked(l.items[2]));
	assert_true(obs_sceneitem_locked(l.items[3]));

	free_fixture(&f);
}

/* A group with one item. */
static void ungroup_single_item(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "ungroup-single", 1);

	struct watch w;
	watch_scene(&w, f.scene);
	obs_sceneitem_group_ungroup(f.group);
	unwatch_scene(&w);

	assert_int_equal(w.count, 1);
	assert_item_remove(&w.events[0], &f);
	assert_ungrouped(&f, 1);

	free_fixture(&f);
}

/* An empty group just goes, with its "item_remove". */
static void ungroup_empty_group(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, "ungroup-empty", 0);

	struct watch w;
	watch_scene(&w, f.scene);
	obs_sceneitem_group_ungroup(f.group);
	unwatch_scene(&w);

	assert_int_equal(w.count, 1);
	assert_item_remove(&w.events[0], &f);
	assert_ungrouped(&f, 0);

	free_fixture(&f);
}

/* obs_sceneitem_group_ungroup2(): the same, then "refresh" after the items
 * are back only when `signal` is true. */
static void ungroup2(bool signal)
{
	struct fixture f;
	make_fixture(&f, signal ? "ungroup2-loud" : "ungroup2-quiet", 2);

	struct watch w;
	watch_scene(&w, f.scene);
	obs_sceneitem_group_ungroup2(f.group, signal);
	unwatch_scene(&w);

	assert_int_equal(w.count, signal ? 2 : 1);
	assert_item_remove(&w.events[0], &f);
	if (signal) {
		const struct event *e = &w.events[1];
		assert_int_equal(e->kind, EVENT_REFRESH);
		assert_ptr_equal(e->scene, f.scene);
		assert_int_equal(e->listed.count, 4);
		assert_ptr_equal(e->listed.items[0], f.a);
		assert_ptr_equal(e->listed.items[3], f.b);
	}
	assert_ungrouped(&f, 2);

	free_fixture(&f);
}

static void ungroup2_quiet(void **state)
{
	(void)state;
	ungroup2(false);
}

static void ungroup2_refresh(void **state)
{
	(void)state;
	ungroup2(true);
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
		cmocka_unit_test(null_and_plain_items), cmocka_unit_test(ungroup_restores_items),
		cmocka_unit_test(ungroup_single_item),  cmocka_unit_test(ungroup_empty_group),
		cmocka_unit_test(ungroup2_quiet),       cmocka_unit_test(ungroup2_refresh),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
