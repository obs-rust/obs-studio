/* Characterizes obs_scene_reorder_items2(scene, item_order, item_order_size),
 * which relinks a scene (and its groups) in the order the source list's drag
 * and drop gives, on real scenes of a started libobs (no graphics):
 *
 *   - a NULL scene, a size of 0 or a NULL array gives false;
 *   - an order that would put an item into a group it contains (the item's
 *     source holds the group) gives false and logs one warning naming both,
 *     before anything is locked; the order the scene already has gives
 *     false; in both, nothing moves, no signal fires and the scene is left
 *     unlocked;
 *   - otherwise it gives true, the scene and every group scene list the
 *     order's items in the order's order, each item's parent is the scene of
 *     the group entry it follows (or the scene), every item keeps its one
 *     reference, and each is drawn where it was;
 *   - every item of a group's run (also one already in that group) has its
 *     show/hide hotkeys registered again by the group's source, and an item
 *     leaving a group by the scene's, with their bindings kept;
 *   - one "reorder" fires on the scene after the relink (the scene lists the
 *     new order), none on a group's scene;
 *   - on a showing scene a visible item's source stays shown once and a
 *     hidden one's stays hidden, into and out of a group, and both end at 0
 *     when the scene stops showing;
 *   - no group is ever in its own list when the hotkeys move, whose signals
 *     run handlers that can walk the scene (#7954). The C reference fails this case
 *     (an intentional difference in rust/README.md), so it is skipped there.
 *
 * The recursion crash itself is test_group_recursion; the hidden-group drift
 * of the active-child link is test_group_active_refs.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_reorder_items2_input"
#define SKIP 77
#define MAX_EVENTS 8
#define MAX_ITEMS 8

static int warnings;
static char last_warning[512];

static void count_log(int level, const char *format, va_list args, void *data)
{
	(void)data;
	if (level != LOG_WARNING)
		return;
	char message[sizeof(last_warning)];
	vsnprintf(message, sizeof(message), format, args);
	/* Only the reorder refusal; other warnings are not this test's. */
	if (strncmp(message, "Not reordering", 14) != 0)
		return;
	memcpy(last_warning, message, sizeof(last_warning));
	warnings++;
}

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "reorder items2 input";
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
	for (int i = 0; i < count; i++) {
		obs_sceneitem_t *item = va_arg(args, obs_sceneitem_t *);
		assert_ptr_equal(l.items[i], item);
		assert_ptr_equal(obs_sceneitem_get_scene(item), scene);
	}
	va_end(args);
}

/* What each "reorder" handler call saw. */
struct watch {
	obs_scene_t *scene;
	int count;
	obs_scene_t *signalled[MAX_EVENTS];
	struct list listed[MAX_EVENTS];
};

static void on_reorder(void *data, calldata_t *cd)
{
	struct watch *w = data;
	if (w->count < MAX_EVENTS) {
		w->signalled[w->count] = calldata_ptr(cd, "scene");
		w->listed[w->count] = list_of(w->scene);
	}
	w->count++;
}

static void watch_scene(struct watch *w, obs_scene_t *scene)
{
	memset(w, 0, sizeof(*w));
	w->scene = scene;
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(handler, "reorder", on_reorder, w);
}

static void unwatch_scene(struct watch *w)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(w->scene));
	signal_handler_disconnect(handler, "reorder", on_reorder, w);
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

static void assert_corners(const struct corners *actual, const struct corners *expected)
{
	for (int i = 0; i < 3; i++) {
		assert_near(actual->p[i].x, expected->p[i].x, 0.05f);
		assert_near(actual->p[i].y, expected->p[i].y, 0.05f);
	}
}

static void place(obs_sceneitem_t *item, int i)
{
	struct vec2 pos = {10.0f + 30.0f * (float)i, 20.0f + 5.0f * (float)i};
	struct vec2 scale = {1.0f + (float)i, 2.0f};
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_set_rot(item, 15.0f * (float)i);
}

/* The sources that may register a test item's hotkeys: the scene's and its
 * groups'. Hotkeys of the same name from other scenes are not counted. */
#define HOTKEY_OWNERS 3
static obs_source_t *hotkey_owners[HOTKEY_OWNERS];

/* The item's "show" hotkey, found by name, counted per owner. */
struct find_show {
	const char *name;
	obs_hotkey_id id[HOTKEY_OWNERS];
	int found[HOTKEY_OWNERS];
};

static bool find_show_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	struct find_show *f = data;
	if (strcmp(obs_hotkey_get_name(key), f->name) != 0 ||
	    obs_hotkey_get_registerer_type(key) != OBS_HOTKEY_REGISTERER_SOURCE)
		return true;
	for (int i = 0; i < HOTKEY_OWNERS; i++) {
		if (hotkey_owners[i] &&
		    obs_weak_source_references_source(obs_hotkey_get_registerer(key), hotkey_owners[i])) {
			f->id[i] = id;
			f->found[i]++;
		}
	}
	return true;
}

/* The item's show hotkey is registered once, by owner `owner`, and by no
 * other owner. */
static obs_hotkey_id assert_show_hotkey_of(obs_sceneitem_t *item, int owner)
{
	char name[64];
	snprintf(name, sizeof(name), "libobs.show_scene_item.%" PRIi64, obs_sceneitem_get_id(item));
	struct find_show f = {.name = name};
	obs_enum_hotkeys(find_show_hotkey, &f);
	for (int i = 0; i < HOTKEY_OWNERS; i++) {
		if (f.found[i] != (i == owner ? 1 : 0)) {
			fprintf(stderr, "%s: %d by owner %d, expected owner %d\n", name, f.found[i], i, owner);
			fail();
		}
	}
	return f.id[owner];
}

struct find_binding {
	obs_hotkey_id id;
	obs_key_combination_t combo;
	int found;
};

static bool find_binding(void *data, size_t idx, obs_hotkey_binding_t *binding)
{
	(void)idx;
	struct find_binding *f = data;
	if (obs_hotkey_binding_get_hotkey_id(binding) == f->id) {
		f->combo = obs_hotkey_binding_get_key_combination(binding);
		f->found++;
	}
	return true;
}

static void assert_bound(obs_hotkey_id id, obs_key_t key)
{
	struct find_binding f = {id, {0}, 0};
	obs_enum_hotkey_bindings(find_binding, &f);
	assert_int_equal(f.found, 1);
	assert_int_equal(f.combo.key, key);
}

static long show_refs(obs_source_t *source)
{
	return os_atomic_load_long(&source->show_refs);
}

/* A NULL scene, a size of 0, a NULL array: false, nothing moved, no signal,
 * no warning. */
static void refuses_null_and_empty(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder2-null");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder2-null-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	assert_non_null(a);
	assert_non_null(b);
	struct obs_sceneitem_order_info order[] = {{NULL, b}, {NULL, a}};

	struct watch w;
	watch_scene(&w, scene);
	warnings = 0;
	assert_false(obs_scene_reorder_items2(NULL, order, 2));
	assert_false(obs_scene_reorder_items2(scene, order, 0));
	assert_false(obs_scene_reorder_items2(scene, NULL, 2));
	assert_false(obs_scene_reorder_items2(NULL, NULL, 0));
	unwatch_scene(&w);

	assert_int_equal(w.count, 0);
	assert_int_equal(warnings, 0);
	assert_list(scene, 2, a, b);
	assert_int_equal(os_atomic_load_long(&a->ref), 1);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* The order the scene already has (the group's run included): false,
 * nothing moved, no signal, the scene left unlocked. (An order that is not
 * the scene's items, each once, is refused only by the Rust check, #2895:
 * the C relinks it, so it is not characterized here.) */
static void refuses_the_current_order(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder2-same");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder2-same-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "reorder2-same-g");
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	obs_sceneitem_t *g1 = obs_scene_add(inner, input);
	obs_sceneitem_t *g2 = obs_scene_add(inner, input);
	assert_non_null(g1);
	assert_non_null(g2);

	struct obs_sceneitem_order_info same[] = {{NULL, a}, {NULL, b}, {NULL, group}, {group, g1}, {group, g2}};

	struct watch w, wg;
	watch_scene(&w, scene);
	watch_scene(&wg, inner);
	warnings = 0;
	assert_false(obs_scene_reorder_items2(scene, same, 5));
	assert_false(obs_scene_reorder_items2(scene, same, 5));
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_int_equal(w.count, 0);
	assert_int_equal(wg.count, 0);
	assert_int_equal(warnings, 0);
	assert_list(scene, 3, a, b, group);
	assert_list(inner, 2, g1, g2);

	/* The scene was left unlocked: another order goes through. */
	struct obs_sceneitem_order_info swapped[] = {{NULL, a}, {NULL, b}, {NULL, group}, {group, g2}, {group, g1}};
	watch_scene(&w, scene);
	assert_true(obs_scene_reorder_items2(scene, swapped, 5));
	unwatch_scene(&w);
	assert_int_equal(w.count, 1);
	assert_list(scene, 3, a, b, group);
	assert_list(inner, 2, g2, g1);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* Moving into a group an item whose source holds that group: false and one
 * warning naming the item's source and the group, before anything changes,
 * even when the rest of the order would be refused too. An item already in
 * the group, or an entry whose group is not a group, is not checked. */
static void refuses_a_move_that_would_recurse(void **state)
{
	(void)state;
	obs_scene_t *a = obs_scene_create("reorder2-recurse-a");
	obs_scene_t *b = obs_scene_create("reorder2-recurse-b");
	assert_non_null(a);
	assert_non_null(b);
	obs_sceneitem_t *g_in_a = obs_scene_add_group(a, "reorder2-recurse-g");
	assert_non_null(g_in_a);
	obs_sceneitem_t *a_in_b = obs_scene_add(b, obs_scene_get_source(a));
	obs_sceneitem_t *g_in_b = obs_scene_add(b, obs_sceneitem_get_source(g_in_a));
	obs_source_t *input = new_input("reorder2-recurse-input");
	obs_sceneitem_t *box = obs_scene_add(b, input);
	assert_non_null(a_in_b);
	assert_non_null(g_in_b);
	assert_non_null(box);

	struct obs_sceneitem_order_info into_group[] = {{NULL, g_in_b}, {g_in_b, a_in_b}, {NULL, box}};
	struct obs_sceneitem_order_info and_left_out[] = {{NULL, g_in_b}, {g_in_b, a_in_b}};

	struct watch w;
	watch_scene(&w, b);
	warnings = 0;
	assert_false(obs_scene_reorder_items2(b, into_group, 3));
	assert_int_equal(warnings, 1);
	assert_string_equal(
		last_warning,
		"Not reordering: 'reorder2-recurse-a' cannot go into group 'reorder2-recurse-g', which it contains");
	assert_false(obs_scene_reorder_items2(b, and_left_out, 2));
	assert_int_equal(warnings, 2);
	unwatch_scene(&w);

	assert_int_equal(w.count, 0);
	assert_list(b, 3, a_in_b, g_in_b, box);

	/* A box into the group is fine, and the scene was left unlocked. */
	struct obs_sceneitem_order_info box_in[] = {{NULL, a_in_b}, {NULL, g_in_b}, {g_in_b, box}};
	warnings = 0;
	assert_true(obs_scene_reorder_items2(b, box_in, 3));
	assert_int_equal(warnings, 0);
	assert_list(b, 2, a_in_b, g_in_b);
	assert_list(obs_sceneitem_group_get_scene(g_in_b), 1, box);

	obs_source_release(input);
	obs_scene_release(b);
	obs_scene_release(a);
	drain();
}

/* A top-level reorder: true, the new order, one "reorder" after it. */
static void reorders_the_scene(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder2-plain");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder2-plain-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	obs_sceneitem_t *c = obs_scene_add(scene, input);
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(c);

	struct obs_sceneitem_order_info order[] = {{NULL, c}, {NULL, a}, {NULL, b}};
	struct watch w;
	watch_scene(&w, scene);
	assert_true(obs_scene_reorder_items2(scene, order, 3));
	unwatch_scene(&w);

	assert_list(scene, 3, c, a, b);
	assert_int_equal(w.count, 1);
	assert_ptr_equal(w.signalled[0], scene);
	assert_int_equal(w.listed[0].count, 3);
	assert_ptr_equal(w.listed[0].items[0], c);
	assert_ptr_equal(w.listed[0].items[1], a);
	assert_ptr_equal(w.listed[0].items[2], b);
	for (int i = 0; i < 3; i++)
		assert_int_equal(os_atomic_load_long(&order[i].item->ref), 1);

	/* The same order again: false, no "reorder". */
	watch_scene(&w, scene);
	assert_false(obs_scene_reorder_items2(scene, order, 3));
	unwatch_scene(&w);
	assert_list(scene, 3, c, a, b);
	assert_int_equal(w.count, 0);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* Items into, out of and between groups: the lists, parents, transforms,
 * hotkeys and the one "reorder" on the scene. */
static void moves_items_between_groups(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder2-groups");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder2-groups-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *b = obs_scene_add(scene, input);
	obs_sceneitem_t *g = obs_scene_add_group(scene, "reorder2-groups-g");
	obs_sceneitem_t *h = obs_scene_add_group(scene, "reorder2-groups-h");
	assert_non_null(a);
	assert_non_null(b);
	assert_non_null(g);
	assert_non_null(h);
	obs_scene_t *g_scene = obs_sceneitem_group_get_scene(g);
	obs_scene_t *h_scene = obs_sceneitem_group_get_scene(h);
	/* Added in the scene and moved into g, so every item's id (and so its
	 * hotkeys' names) is unique. */
	obs_sceneitem_t *g1 = obs_scene_add(scene, input);
	assert_non_null(g1);
	obs_sceneitem_group_add_item(g, g1);
	assert_list(g_scene, 1, g1);
	place(a, 1);
	place(b, 2);
	place(g1, 3);
	struct corners a_was = on_canvas(NULL, a);
	struct corners b_was = on_canvas(NULL, b);
	struct corners g1_was = on_canvas(g, g1);

	obs_source_t *scene_source = obs_scene_get_source(scene);
	obs_source_t *g_source = obs_sceneitem_get_source(g);
	obs_source_t *h_source = obs_sceneitem_get_source(h);
	hotkey_owners[0] = scene_source;
	hotkey_owners[1] = g_source;
	hotkey_owners[2] = h_source;
	obs_hotkey_id a_show = assert_show_hotkey_of(a, 0);
	obs_key_combination_t combo = {0, OBS_KEY_F7};
	obs_hotkey_load_bindings(a_show, &combo, 1);
	assert_bound(a_show, OBS_KEY_F7);
	/* obs_sceneitem_group_add_item() left g1's hotkeys with the scene. */
	assert_show_hotkey_of(g1, 0);

	/* a and b into g (after g1, a first), h empty at the bottom. */
	struct obs_sceneitem_order_info into[] = {{NULL, g}, {g, g1}, {g, a}, {g, b}, {NULL, h}};
	struct watch w, wg, wh;
	watch_scene(&w, scene);
	watch_scene(&wg, g_scene);
	watch_scene(&wh, h_scene);
	assert_true(obs_scene_reorder_items2(scene, into, 5));
	unwatch_scene(&wh);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_list(scene, 2, g, h);
	assert_list(g_scene, 3, g1, a, b);
	assert_list(h_scene, 0);
	assert_ptr_equal(obs_sceneitem_get_group(scene, a), g);
	assert_int_equal(w.count, 1);
	assert_ptr_equal(w.signalled[0], scene);
	assert_int_equal(w.listed[0].count, 2);
	assert_int_equal(wg.count, 0);
	assert_int_equal(wh.count, 0);
	struct corners now = on_canvas(g, a);
	assert_corners(&now, &a_was);
	now = on_canvas(g, b);
	assert_corners(&now, &b_was);
	now = on_canvas(g, g1);
	assert_corners(&now, &g1_was);
	a_show = assert_show_hotkey_of(a, 1);
	assert_bound(a_show, OBS_KEY_F7);
	assert_show_hotkey_of(b, 1);
	/* Every item of a group's run is moved to the group, even one that
	 * was already in it. */
	assert_show_hotkey_of(g1, 1);
	assert_int_equal(os_atomic_load_long(&a->ref), 1);

	/* a from g into h, g1 out to the top, b stays in g. */
	struct obs_sceneitem_order_info across[] = {{NULL, g1}, {NULL, h}, {h, a}, {NULL, g}, {g, b}};
	watch_scene(&w, scene);
	watch_scene(&wg, g_scene);
	watch_scene(&wh, h_scene);
	assert_true(obs_scene_reorder_items2(scene, across, 5));
	unwatch_scene(&wh);
	unwatch_scene(&wg);
	unwatch_scene(&w);

	assert_list(scene, 3, g1, h, g);
	assert_list(h_scene, 1, a);
	assert_list(g_scene, 1, b);
	assert_int_equal(w.count, 1);
	assert_int_equal(wg.count, 0);
	assert_int_equal(wh.count, 0);
	now = on_canvas(h, a);
	assert_corners(&now, &a_was);
	now = on_canvas(g, b);
	assert_corners(&now, &b_was);
	now = on_canvas(NULL, g1);
	assert_corners(&now, &g1_was);
	a_show = assert_show_hotkey_of(a, 2);
	assert_bound(a_show, OBS_KEY_F7);
	assert_show_hotkey_of(g1, 0);
	assert_show_hotkey_of(b, 1);

	/* Everything back out to the top. */
	struct obs_sceneitem_order_info out[] = {{NULL, a}, {NULL, b}, {NULL, g1}, {NULL, g}, {NULL, h}};
	assert_true(obs_scene_reorder_items2(scene, out, 5));
	assert_list(scene, 5, a, b, g1, g, h);
	assert_list(g_scene, 0);
	assert_list(h_scene, 0);
	now = on_canvas(NULL, a);
	assert_corners(&now, &a_was);
	now = on_canvas(NULL, b);
	assert_corners(&now, &b_was);
	a_show = assert_show_hotkey_of(a, 0);
	assert_bound(a_show, OBS_KEY_F7);
	assert_show_hotkey_of(b, 0);
	memset(hotkey_owners, 0, sizeof(hotkey_owners));

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

/* On a showing scene a visible item's source stays shown once, a hidden
 * one's stays hidden, into and out of a group, and both end at 0. */
static void active_children_follow_the_items(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("reorder2-active");
	assert_non_null(scene);
	obs_source_t *shown = new_input("reorder2-active-shown");
	obs_source_t *hidden = new_input("reorder2-active-hidden");
	obs_sceneitem_t *s = obs_scene_add(scene, shown);
	obs_sceneitem_t *x = obs_scene_add(scene, hidden);
	obs_sceneitem_t *g = obs_scene_add_group(scene, "reorder2-active-g");
	assert_non_null(s);
	assert_non_null(x);
	assert_non_null(g);
	obs_sceneitem_set_visible(x, false);

	obs_source_t *scene_source = obs_scene_get_source(scene);
	obs_source_inc_showing(scene_source);
	assert_int_equal(show_refs(shown), 1);
	assert_int_equal(show_refs(hidden), 0);

	struct obs_sceneitem_order_info into[] = {{NULL, g}, {g, s}, {g, x}};
	assert_true(obs_scene_reorder_items2(scene, into, 3));
	assert_list(obs_sceneitem_group_get_scene(g), 2, s, x);
	assert_int_equal(show_refs(obs_sceneitem_get_source(g)), 1);
	assert_int_equal(show_refs(shown), 1);
	assert_int_equal(show_refs(hidden), 0);

	struct obs_sceneitem_order_info out[] = {{NULL, x}, {NULL, g}, {NULL, s}};
	assert_true(obs_scene_reorder_items2(scene, out, 3));
	assert_list(scene, 3, x, g, s);
	assert_int_equal(show_refs(shown), 1);
	assert_int_equal(show_refs(hidden), 0);

	obs_source_dec_showing(scene_source);
	assert_int_equal(show_refs(obs_sceneitem_get_source(g)), 0);
	assert_int_equal(show_refs(shown), 0);
	assert_int_equal(show_refs(hidden), 0);

	obs_source_release(hidden);
	obs_source_release(shown);
	obs_scene_release(scene);
	drain();
}

static bool running_c_reference(void)
{
	const char *names[] = {"LD_LIBRARY_PATH", "DYLD_FRAMEWORK_PATH", "PATH"};
	for (size_t i = 0; i < 3; i++) {
		const char *value = getenv(names[i]);
		if (value && strstr(value, "obs-c-reference"))
			return true;
	}
	return false;
}

struct self_walk {
	obs_sceneitem_t *group;
	int calls;
	int wrong;
	int left;
};

static bool find_self(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct self_walk *w = param;
	if (item == w->group)
		w->wrong++;
	return item != w->group && --w->left > 0;
}

static void on_hotkey(void *data, calldata_t *cd)
{
	(void)cd;
	struct self_walk *w = data;
	w->calls++;
	w->left = MAX_ITEMS;
	obs_scene_enum_items(obs_sceneitem_group_get_scene(w->group), find_self, w);
}

/* The item before the group moves into it, the frontend's most common move. */
static void a_group_is_never_in_itself(void **state)
{
	(void)state;
	if (running_c_reference()) {
		fprintf(stderr, "skipped: libobs-c-reference fails this case\n");
		return;
	}
	obs_scene_t *scene = obs_scene_create("reorder2-self");
	assert_non_null(scene);
	obs_source_t *input = new_input("reorder2-self-input");
	obs_sceneitem_t *a = obs_scene_add(scene, input);
	obs_sceneitem_t *g = obs_scene_add_group(scene, "reorder2-self-group");
	assert_non_null(a);
	assert_non_null(g);

	struct self_walk w = {.group = g};
	signal_handler_t *core = obs_get_signal_handler();
	signal_handler_connect(core, "hotkey_register", on_hotkey, &w);
	signal_handler_connect(core, "hotkey_unregister", on_hotkey, &w);
	struct obs_sceneitem_order_info into[] = {{NULL, g}, {g, a}};
	assert_true(obs_scene_reorder_items2(scene, into, 2));
	signal_handler_disconnect(core, "hotkey_unregister", on_hotkey, &w);
	signal_handler_disconnect(core, "hotkey_register", on_hotkey, &w);

	assert_true(w.calls >= 2);
	assert_int_equal(w.wrong, 0);
	assert_list(obs_sceneitem_group_get_scene(g), 1, a);

	obs_source_release(input);
	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(count_log, NULL);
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
		cmocka_unit_test(refuses_null_and_empty),
		cmocka_unit_test(refuses_the_current_order),
		cmocka_unit_test(refuses_a_move_that_would_recurse),
		cmocka_unit_test(reorders_the_scene),
		cmocka_unit_test(moves_items_between_groups),
		cmocka_unit_test(active_children_follow_the_items),
		cmocka_unit_test(a_group_is_never_in_itself),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
