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
 * The call runs other code while it holds the scene's locks: "item_transform"
 * handlers of the scene and of the group, and the sizes and child lists of the
 * items' sources. That code can walk the scene and change it (#7925):
 *
 *   - no group is ever in its own list, and each item is always in one list,
 *     once;
 *   - when it takes an item or the group out of the scene before the items
 *     move, the call returns NULL, takes the group out again and leaves the
 *     other items as they were;
 *   - when it adds to the group, moves it or changes the order, the call goes
 *     on;
 *   - when it removes an item that is in the group already, the item's source
 *     is no longer shown, and when it removes the group, then or in its
 *     "item_add", the call returns NULL.
 *
 * An array that has an item twice gives NULL before anything is created.
 *
 * The C reference fails those cases, some of them with a crash (an intentional
 * difference in rust/README.md), so they are skipped there.
 *
 * An argument is a cmocka test filter: only the cases it matches run.
 *
 * The hidden-group drift of the active-child link is test_group_active_refs.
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

/* While set: runs in the size reads and child walks of the inputs on this
 * thread. The video and destruction threads do both, too. */
static THREAD_LOCAL void (*source_hook)(void);

static uint32_t input_width(void *data)
{
	(void)data;
	if (source_hook)
		source_hook();
	return 64;
}

static void input_enum(void *data, obs_source_enum_proc_t callback, void *param)
{
	(void)data;
	(void)callback;
	(void)param;
	if (source_hook)
		source_hook();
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

/* ------------------------------------------------------------------------- */
/* What runs during the call (#7925) */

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

#define WALK_MAX 32

struct walk {
	int count;
	obs_sceneitem_t *items[WALK_MAX];
};

/* Stops when the list does not end. */
static bool walk_item(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	struct walk *w = param;
	w->items[w->count++] = item;
	return w->count < WALK_MAX;
}

static void walk_add(struct walk *w, obs_scene_t *scene)
{
	if (w->count < WALK_MAX)
		obs_scene_enum_items(scene, walk_item, w);
}

static int walk_count(const struct walk *w, const obs_sceneitem_t *item)
{
	int count = 0;
	for (int i = 0; i < w->count; i++)
		count += w->items[i] == item;
	return count;
}

enum act {
	ACT_NONE,
	ACT_REMOVE_ITEM,
	ACT_MOVE_TO_OTHER_GROUP,
	ACT_NESTED_INSERT,
	ACT_REMOVE_GROUP,
	ACT_UNGROUP,
	ACT_ADD_TO_GROUP,
	ACT_REORDER,
	ACT_MOVE_GROUP,
};

enum when {
	IN_SCENE,
	IN_GROUP,
	ON_ADD,
};

/* One call under watch, on the thread that makes it. */
static THREAD_LOCAL struct during {
	obs_scene_t *scene;
	obs_source_t *input;
	obs_sceneitem_t *other;
	obs_sceneitem_t *watched[4];
	int watched_count;
	/* What a handler does in the first "item_transform" of the scene, or of
	 * the group, or in the group's "item_add", and to which item. */
	enum act act;
	enum when when;
	obs_sceneitem_t *target;
	/* The new group, not held. */
	obs_sceneitem_t *group;
	int scene_transforms;
	int group_transforms;
	int checks;
	int wrong;
	int item_adds;
	bool busy;
} during;

static bool find_new_group(obs_scene_t *scene, obs_sceneitem_t *item, void *param)
{
	(void)scene;
	(void)param;
	if (obs_sceneitem_is_group(item) && item != during.other)
		during.group = item;
	return !during.group;
}

static void count_active(obs_source_t *parent, obs_source_t *child, void *param)
{
	(void)parent;
	(void)child;
	++*(int *)param;
}

static bool check_lists(void)
{
	if (!during.scene || during.busy)
		return false;
	during.busy = true;
	during.checks++;
	if (!during.group)
		obs_scene_enum_items(during.scene, find_new_group, NULL);
	struct walk outer = {0};
	struct walk inner = {0};
	walk_add(&outer, during.scene);
	if (walk_count(&outer, during.group))
		walk_add(&inner, obs_sceneitem_group_get_scene(during.group));
	bool whole = !walk_count(&inner, during.group);
	for (int i = 0; i < during.watched_count; i++) {
		obs_sceneitem_t *item = during.watched[i];
		if (walk_count(&outer, item) + walk_count(&inner, item) != 1)
			whole = false;
	}
	if (!whole)
		during.wrong++;
	during.busy = false;
	return whole;
}

/* The inputs' callbacks run with their source's size lock held, or in the
 * middle of a walk, so they only look at the two lists that the call has
 * locked. */
static void check_lists_from_source(void)
{
	check_lists();
}

static void walk_scene(void)
{
	if (!check_lists())
		return;
	/* Without end when a group is in itself. */
	int sources = 0;
	during.busy = true;
	obs_source_enum_active_tree(obs_scene_get_source(during.scene), count_active, &sources);
	during.busy = false;
}

static void do_act(enum act act)
{
	during.busy = true;
	/* An act on a list that is not whole can crash. */
	if (during.wrong)
		act = ACT_NONE;
	switch (act) {
	case ACT_NONE:
		break;
	case ACT_REMOVE_ITEM:
		obs_sceneitem_remove(during.target);
		break;
	case ACT_MOVE_TO_OTHER_GROUP:
		obs_sceneitem_group_add_item(during.other, during.target);
		break;
	case ACT_NESTED_INSERT:
		obs_scene_insert_group(during.scene, "insert-during-nested", &during.target, 1);
		break;
	case ACT_REMOVE_GROUP:
		obs_sceneitem_remove(during.group);
		break;
	case ACT_UNGROUP:
		obs_sceneitem_group_ungroup(during.group);
		break;
	case ACT_ADD_TO_GROUP:
		obs_scene_add(obs_sceneitem_group_get_scene(during.group), during.input);
		break;
	case ACT_REORDER:
		obs_sceneitem_set_order(during.target, OBS_ORDER_MOVE_TOP);
		break;
	case ACT_MOVE_GROUP: {
		struct vec2 pos = {50.0f, 70.0f};
		obs_sceneitem_set_pos(during.group, &pos);
		obs_sceneitem_set_rot(during.group, 30.0f);
		break;
	}
	}
	during.busy = false;
}

static void on_scene_transform(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	walk_scene();
	if (during.scene && !during.busy && !during.scene_transforms++ && during.when == IN_SCENE)
		do_act(during.act);
}

static void on_group_transform(void *data, calldata_t *cd)
{
	(void)data;
	(void)cd;
	walk_scene();
	if (during.scene && !during.busy && !during.group_transforms++ && during.when == IN_GROUP)
		do_act(during.act);
}

static void on_during_add(void *data, calldata_t *cd)
{
	(void)data;
	if (calldata_ptr(cd, "item") != during.group)
		return;
	during.item_adds++;
	if (during.when == ON_ADD)
		do_act(during.act);
}

/* The new group's scene has its signals before the group is in the scene. */
static void on_source_create(void *data, calldata_t *cd)
{
	(void)data;
	obs_source_t *source = calldata_ptr(cd, "source");
	if (during.scene && strcmp(obs_source_get_name(source), "insert-during-g") == 0)
		signal_handler_connect(obs_source_get_signal_handler(source), "item_transform", on_group_transform,
				       NULL);
}

#define PLACED 4

/* A shown scene with four placed items, each of its own source, and a group
 * with nothing in it. */
struct placed {
	obs_scene_t *scene;
	obs_source_t *inputs[PLACED];
	obs_sceneitem_t *items[PLACED];
	obs_sceneitem_t *other;
	struct corners before[PLACED];
	struct obs_transform_info info[PLACED];
};

static void place_items(struct placed *p)
{
	p->scene = obs_scene_create("insert-during");
	assert_non_null(p->scene);
	for (int i = 0; i < PLACED; i++) {
		p->inputs[i] = new_input("insert-during-input");
		p->items[i] = obs_scene_add(p->scene, p->inputs[i]);
		assert_non_null(p->items[i]);
		obs_sceneitem_addref(p->items[i]);
		struct vec2 pos = {10.3f + 30.7f * (float)i, 20.1f + 5.9f * (float)i};
		struct vec2 scale = {1.1f + (float)i, 2.3f};
		obs_sceneitem_set_pos(p->items[i], &pos);
		obs_sceneitem_set_scale(p->items[i], &scale);
		obs_sceneitem_set_rot(p->items[i], 15.0f * (float)i);
		p->before[i] = on_canvas(NULL, p->items[i]);
		obs_sceneitem_get_info2(p->items[i], &p->info[i]);
	}
	p->other = obs_scene_add_group(p->scene, "insert-during-other");
	assert_non_null(p->other);
	obs_source_inc_active(obs_scene_get_source(p->scene));
}

/* Not moved, not even by a rounding step. */
static void assert_not_moved(struct placed *p, int i)
{
	struct obs_transform_info now;
	obs_sceneitem_get_info2(p->items[i], &now);
	assert_memory_equal(&now.pos, &p->info[i].pos, sizeof(now.pos));
	assert_memory_equal(&now.scale, &p->info[i].scale, sizeof(now.scale));
	assert_memory_equal(&now.rot, &p->info[i].rot, sizeof(now.rot));
}

static void assert_shown(struct placed *p, int i, long refs)
{
	if (show_refs(p->inputs[i]) != refs || os_atomic_load_long(&p->inputs[i]->activate_refs) != refs) {
		fprintf(stderr, "item %d: shown %ld, active %ld, expected %ld\n", i, show_refs(p->inputs[i]),
			os_atomic_load_long(&p->inputs[i]->activate_refs), refs);
		fail();
	}
}

/* The call with `act` in a handler; every point of it sees whole lists. */
static obs_sceneitem_t *insert_during(struct placed *p, obs_sceneitem_t **items, int count, enum act act,
				      enum when when, int target)
{
	memset(&during, 0, sizeof(during));
	during.scene = p->scene;
	during.input = p->inputs[0];
	during.other = p->other;
	during.act = act;
	during.when = when;
	during.target = p->items[target];
	/* Not the item that an act takes out. */
	for (int i = 0; i < PLACED; i++) {
		if (act == ACT_NONE || (i != target && act != ACT_UNGROUP && act != ACT_REMOVE_GROUP))
			during.watched[during.watched_count++] = p->items[i];
	}
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(p->scene));
	signal_handler_connect(handler, "item_transform", on_scene_transform, NULL);
	signal_handler_connect(handler, "item_add", on_during_add, NULL);
	signal_handler_connect(obs_get_signal_handler(), "source_create", on_source_create, NULL);
	source_hook = check_lists_from_source;

	obs_sceneitem_t *group = obs_scene_insert_group(p->scene, "insert-during-g", items, (size_t)count);

	source_hook = NULL;
	during.scene = NULL;
	signal_handler_disconnect(obs_get_signal_handler(), "source_create", on_source_create, NULL);
	signal_handler_disconnect(handler, "item_add", on_during_add, NULL);
	signal_handler_disconnect(handler, "item_transform", on_scene_transform, NULL);
	if (during.wrong) {
		fprintf(stderr, "%d of %d checks saw a list that was not whole\n", during.wrong, during.checks);
		fail();
	}
	assert_true(during.checks > 0);
	return group;
}

/* Every reference but the test's own is gone. */
static void assert_last_source(obs_source_t *source)
{
	drain();
	obs_weak_source_t *weak = obs_source_get_weak_source(source);
	obs_source_release(source);
	assert_true(obs_weak_source_expired(weak));
	obs_weak_source_release(weak);
	drain();
}

/* Nothing is shown when the scene is not; ends the scene, and every source
 * with it. */
static void drop_placed(struct placed *p)
{
	obs_source_t *source = obs_scene_get_source(p->scene);
	obs_source_dec_active(source);
	for (int i = 0; i < PLACED; i++) {
		assert_shown(p, i, 0);
		obs_sceneitem_release(p->items[i]);
	}
	/* The scene's canvas holds a reference until the scene is removed. */
	obs_source_remove(source);
	assert_last_source(source);
	assert_no_source("insert-during-g");
	for (int i = 0; i < PLACED; i++)
		assert_last_source(p->inputs[i]);
}

static void lists_are_whole_during_the_call(void **state)
{
	(void)state;
	for (int count = 1; count <= 3; count++) {
		for (int order = 0; order < 6; order++) {
			static const int orders[6][3] = {{0, 1, 2}, {0, 2, 1}, {1, 0, 2},
							 {1, 2, 0}, {2, 0, 1}, {2, 1, 0}};
			struct placed p;
			place_items(&p);
			obs_sceneitem_t *items[3];
			for (int i = 0; i < count; i++)
				items[i] = p.items[orders[order][i]];

			obs_sceneitem_t *group = insert_during(&p, items, count, ACT_NONE, IN_SCENE, 0);

			assert_group(p.scene, group, "insert-during-g", count);
			/* Every item signalled in the scene, then in the group. */
			assert_true(during.scene_transforms >= count);
			assert_true(during.group_transforms >= count);
			assert_int_equal(during.item_adds, 1);
			for (int i = 0; i < count; i++) {
				int at = orders[order][i];
				struct corners now = on_canvas(group, p.items[at]);
				assert_corners(&now, &p.before[at]);
			}
			for (int i = 0; i < PLACED; i++)
				assert_shown(&p, i, 1);
			drop_placed(&p);
		}
	}
}

/* A handler takes an item or the group out before the items move. */
static void a_change_that_refuses(enum act act)
{
	for (int target = 0; target < 3; target++) {
		struct placed p;
		place_items(&p);
		obs_sceneitem_t *items[] = {p.items[0], p.items[1], p.items[2]};

		obs_sceneitem_t *group = insert_during(&p, items, 3, act, IN_SCENE, target);

		assert_null(group);
		assert_int_equal(during.item_adds, 0);
		assert_no_source("insert-during-g");
		bool item_left = act != ACT_REMOVE_GROUP && act != ACT_UNGROUP;
		for (int i = 0; i < PLACED; i++) {
			bool left = item_left && i == target;
			assert_shown(&p, i, act == ACT_REMOVE_ITEM && left ? 0 : 1);
			if (left)
				continue;
			assert_ptr_equal(obs_sceneitem_get_scene(p.items[i]), p.scene);
			assert_not_moved(&p, i);
			assert_int_equal(os_atomic_load_long(&p.items[i]->ref), 2);
		}
		struct list l = list_of(p.scene);
		/* The item that left, or in its place the nested call's group. */
		assert_int_equal(l.count, PLACED + 1 - (item_left && act != ACT_NESTED_INSERT));
		if (act == ACT_REMOVE_ITEM)
			assert_null(obs_sceneitem_get_scene(p.items[target]));
		if (act == ACT_MOVE_TO_OTHER_GROUP)
			assert_ptr_equal(obs_sceneitem_get_group(p.scene, p.items[target]), p.other);
		drop_placed(&p);
	}
}

static void removed_item_refuses(void **state)
{
	(void)state;
	a_change_that_refuses(ACT_REMOVE_ITEM);
}

static void item_moved_to_another_group_refuses(void **state)
{
	(void)state;
	a_change_that_refuses(ACT_MOVE_TO_OTHER_GROUP);
}

static void nested_insert_refuses(void **state)
{
	(void)state;
#ifdef __SANITIZE_THREAD__
	/* The handler creates a source with the scene locked, and a group's
	 * source that is destroyed looks for its items with the canvas's sources
	 * locked: TSan reports the two orders (#7980). */
	skip();
#endif
	a_change_that_refuses(ACT_NESTED_INSERT);
}

static void removed_group_refuses(void **state)
{
	(void)state;
	a_change_that_refuses(ACT_REMOVE_GROUP);
	a_change_that_refuses(ACT_UNGROUP);
}

/* A handler adds to the group, moves it or changes the scene's order. */
static void other_changes_are_fine(void **state)
{
	(void)state;
	const enum act acts[] = {ACT_ADD_TO_GROUP, ACT_REORDER, ACT_MOVE_GROUP};
	for (int a = 0; a < 3; a++) {
		struct placed p;
		place_items(&p);
		obs_sceneitem_t *items[] = {p.items[0], p.items[1], p.items[2]};

		obs_sceneitem_t *group = insert_during(&p, items, 3, acts[a], IN_SCENE, 0);

		int inner = acts[a] == ACT_ADD_TO_GROUP ? 4 : 3;
		obs_scene_t *inside = assert_group(p.scene, group, "insert-during-g", inner);
		struct list l = list_of(inside);
		for (int i = 0; i < 3; i++) {
			assert_ptr_equal(l.items[i], p.items[i]);
			struct corners now = on_canvas(group, p.items[i]);
			assert_corners(&now, &p.before[i]);
		}
		assert_list(p.scene, 3, group, p.items[3], p.other);
		assert_int_equal(during.item_adds, 1);
		/* The item added to the group shares the first one's source. */
		assert_shown(&p, 0, acts[a] == ACT_ADD_TO_GROUP ? 2 : 1);
		for (int i = 1; i < PLACED; i++)
			assert_shown(&p, i, 1);
		drop_placed(&p);
	}
}

/* A handler removes an item in the first "item_transform" of the group: the
 * items are all in the group then. */
static void an_item_removed_in_the_group_is_not_shown(void **state)
{
	(void)state;
	for (int target = 0; target < 3; target++) {
		struct placed p;
		place_items(&p);
		obs_sceneitem_t *items[] = {p.items[0], p.items[1], p.items[2]};

		obs_sceneitem_t *group = insert_during(&p, items, 3, ACT_REMOVE_ITEM, IN_GROUP, target);

		assert_group(p.scene, group, "insert-during-g", 2);
		assert_null(obs_sceneitem_get_scene(p.items[target]));
		assert_int_equal(os_atomic_load_long(&p.items[target]->ref), 1);
		assert_int_equal(during.item_adds, 1);
		assert_shown(&p, target, 0);
		for (int i = 0; i < PLACED; i++) {
			if (i != target)
				assert_shown(&p, i, 1);
		}
		assert_int_equal(show_refs(obs_sceneitem_get_source(group)), 1);
		drop_placed(&p);
	}
}

/* A handler removes the group, or ungroups it, with the items in it. */
static void a_group_that_goes(enum when when)
{
	const enum act acts[] = {ACT_REMOVE_GROUP, ACT_UNGROUP};
	for (int a = 0; a < 2; a++) {
		struct placed p;
		place_items(&p);
		obs_sceneitem_t *items[] = {p.items[0], p.items[1], p.items[2]};

		assert_null(insert_during(&p, items, 3, acts[a], when, 0));

		assert_int_equal(during.item_adds, when == ON_ADD);
		/* Ungrouped: three new items take the group's place. */
		bool ungrouped = acts[a] == ACT_UNGROUP;
		assert_int_equal(list_of(p.scene).count, ungrouped ? PLACED + 1 : 2);
		/* An ungrouped group's sources are shown for it, too, until its
		 * own source is destroyed. */
		drain();
		for (int i = 0; i < 3; i++)
			assert_shown(&p, i, ungrouped ? 1 : 0);
		assert_shown(&p, 3, 1);
		drop_placed(&p);
	}
}

static void a_group_removed_with_its_items(void **state)
{
	(void)state;
	a_group_that_goes(IN_GROUP);
}

/* The caller would get a pointer that nothing holds. */
static void a_group_removed_when_it_is_added(void **state)
{
	(void)state;
	a_group_that_goes(ON_ADD);
}

/* An array that has an item twice: NULL, and nothing is created. The C crashes
 * when it is the scene's first item, and can lose the item between the two. */
static void an_item_given_twice_refuses(void **state)
{
	(void)state;
	static const struct {
		int count;
		int at[3];
	} arrays[] = {{2, {1, 1}}, {3, {0, 0, 1}}, {3, {0, 1, 0}}, {3, {1, 0, 0}}, {3, {1, 2, 1}}};
	for (size_t a = 0; a < sizeof(arrays) / sizeof(arrays[0]); a++) {
		struct placed p;
		place_items(&p);
		obs_sceneitem_t *items[3] = {0};
		for (int i = 0; i < arrays[a].count; i++)
			items[i] = p.items[arrays[a].at[i]];
		struct watch w;
		watch_scene(&w, p.scene);
		obs_sceneitem_t *group =
			obs_scene_insert_group(p.scene, "insert-during-g", items, (size_t)arrays[a].count);

		unwatch_scene(&w);
		assert_null(group);
		assert_int_equal(w.count, 0);
		assert_no_source("insert-during-g");
		assert_list(p.scene, PLACED + 1, p.items[0], p.items[1], p.items[2], p.items[3], p.other);
		for (int i = 0; i < PLACED; i++) {
			assert_not_moved(&p, i);
			assert_shown(&p, i, 1);
			assert_int_equal(os_atomic_load_long(&p.items[i]->ref), 2);
		}
		drop_placed(&p);
	}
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
		.enum_active_sources = input_enum,
		.enum_all_sources = input_enum,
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

int main(int argc, char **argv)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(null_scene_returns_null),           cmocka_unit_test(refuses_foreign_items_and_groups),
		cmocka_unit_test(without_items_appends_empty_group), cmocka_unit_test(moves_items_in_array_order),
		cmocka_unit_test(keeps_items_where_they_are_drawn),  cmocka_unit_test(active_children_follow_the_items),
	};
	const struct CMUnitTest during_the_call[] = {
		cmocka_unit_test(lists_are_whole_during_the_call),
		cmocka_unit_test(removed_item_refuses),
		cmocka_unit_test(item_moved_to_another_group_refuses),
		cmocka_unit_test(nested_insert_refuses),
		cmocka_unit_test(removed_group_refuses),
		cmocka_unit_test(other_changes_are_fine),
		cmocka_unit_test(an_item_removed_in_the_group_is_not_shown),
		cmocka_unit_test(a_group_removed_with_its_items),
		cmocka_unit_test(a_group_removed_when_it_is_added),
		cmocka_unit_test(an_item_given_twice_refuses),
	};
	if (argc > 1)
		cmocka_set_test_filter(argv[1]);
	int failed = cmocka_run_group_tests(tests, setup, teardown);
	if (running_c_reference()) {
		fprintf(stderr, "skipped: libobs-c-reference fails the cases of what runs during the call\n");
		return failed;
	}
	return failed + cmocka_run_group_tests(during_the_call, setup, teardown);
}
