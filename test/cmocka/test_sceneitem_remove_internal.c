/* Characterization of obs_sceneitem_remove_internal()
 * (libobs/obs-sceneitem-remove-internal.c.h, #7203), the per-item unlink that
 * obs_sceneitem_remove(), the scene teardown walk remove_all_items() and the
 * render walk's prune run with the scene's full lock held. On real libobs (no
 * graphics), through obs_sceneitem_remove() and a scene's destroy:
 *
 * - a selected item is deselected first: one "item_deselect" on its parent
 *   scene, which already sees the item removed, still in the list with its
 *   parent, still visible and with both transitions;
 * - it is then hidden without a signal (no "item_visible": the internal
 *   obs_sceneitem_set_visibility() sends none), detached (out of the list,
 *   no parent, its own prev and next left as they were) and one
 *   "item_remove" carries the parent read first; that handler sees the item
 *   removed, unselected, hidden, unlisted, parentless and still holding both
 *   transitions;
 * - both transitions are cleared after the signal, and their sources, held
 *   only by the item, are released;
 * - a hidden, unselected item gets no select, deselect or visibility signal,
 *   only the "item_remove";
 * - an item of a group goes the same way on the group's scene, and the outer
 *   scene sees nothing;
 * - a scene's destroy unlinks each item the same way, in list order.
 *
 * obs_startup() may fail without a display on Linux; the cases then skip. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <string.h>

#include <obs-internal.h>
#include <obs-scene.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "test_sceneitem_remove_internal_box"
#define MAX_EVENTS 16

static bool obs_up;
static volatile long destroyed;

static const char *box_name(void *type_data)
{
	(void)type_data;
	return "box";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void box_destroy(void *data)
{
	(void)data;
	os_atomic_inc_long(&destroyed);
}

static uint32_t box_size(void *data)
{
	(void)data;
	return 16;
}

static void register_box(void)
{
	struct obs_source_info info;
	memset(&info, 0, sizeof(info));
	info.id = BOX_ID;
	info.type = OBS_SOURCE_TYPE_INPUT;
	info.output_flags = OBS_SOURCE_VIDEO;
	info.get_name = box_name;
	info.create = box_create;
	info.destroy = box_destroy;
	info.get_width = box_size;
	info.get_height = box_size;
	obs_register_source(&info);
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

/* ------------------------------------------------------------------------ */
/* What each signal saw                                                     */

enum kind {
	EV_SELECT = 1,
	EV_DESELECT,
	EV_VISIBLE,
	EV_REMOVE,
};

struct event {
	enum kind kind;
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	bool removed;
	obs_scene_t *parent;
	bool visible;
	bool user_visible;
	bool selected;
	/* Whether the item is in the signalling scene's list. */
	bool listed;
	bool show_transition;
	bool hide_transition;
};

static struct event events[MAX_EVENTS];
static size_t event_count;

static void events_reset(void)
{
	memset(events, 0, sizeof(events));
	event_count = 0;
}

static bool in_list(obs_scene_t *scene, obs_sceneitem_t *item)
{
	for (obs_sceneitem_t *i = scene->first_item; i; i = i->next)
		if (i == item)
			return true;
	return false;
}

static void record(enum kind kind, calldata_t *cd)
{
	obs_scene_t *scene = calldata_ptr(cd, "scene");
	obs_sceneitem_t *item = calldata_ptr(cd, "item");
	struct event e = {
		.kind = kind,
		.scene = scene,
		.item = item,
		.removed = item->removed,
		.parent = item->parent,
		.visible = os_atomic_load_bool(&item->visible),
		.user_visible = os_atomic_load_bool(&item->user_visible),
		.selected = item->selected,
		.listed = scene ? in_list(scene, item) : false,
		.show_transition = item->show_transition != NULL,
		.hide_transition = item->hide_transition != NULL,
	};
	if (event_count < MAX_EVENTS)
		events[event_count] = e;
	event_count++;
}

static void on_select(void *param, calldata_t *cd)
{
	(void)param;
	record(EV_SELECT, cd);
}

static void on_deselect(void *param, calldata_t *cd)
{
	(void)param;
	record(EV_DESELECT, cd);
}

static void on_visible(void *param, calldata_t *cd)
{
	(void)param;
	record(EV_VISIBLE, cd);
}

static void on_remove(void *param, calldata_t *cd)
{
	(void)param;
	record(EV_REMOVE, cd);
}

static void watch(obs_scene_t *scene, bool on)
{
	signal_handler_t *sh = obs_source_get_signal_handler(obs_scene_get_source(scene));
	if (on) {
		signal_handler_connect(sh, "item_select", on_select, NULL);
		signal_handler_connect(sh, "item_deselect", on_deselect, NULL);
		signal_handler_connect(sh, "item_visible", on_visible, NULL);
		signal_handler_connect(sh, "item_remove", on_remove, NULL);
	} else {
		signal_handler_disconnect(sh, "item_select", on_select, NULL);
		signal_handler_disconnect(sh, "item_deselect", on_deselect, NULL);
		signal_handler_disconnect(sh, "item_visible", on_visible, NULL);
		signal_handler_disconnect(sh, "item_remove", on_remove, NULL);
	}
}

/* A box held only by the item `scene` adds for it. */
static obs_sceneitem_t *add_box(obs_scene_t *scene, const char *name)
{
	obs_source_t *box = obs_source_create_private(BOX_ID, name, NULL);
	assert_non_null(box);
	obs_sceneitem_t *item = obs_scene_add(scene, box);
	assert_non_null(item);
	obs_source_release(box);
	return item;
}

/* A box held only by `item`, as its show or hide transition. */
static void give_transition(obs_sceneitem_t *item, bool show, const char *name)
{
	obs_source_t *box = obs_source_create_private(BOX_ID, name, NULL);
	assert_non_null(box);
	obs_sceneitem_set_transition(item, show, box);
	obs_source_release(box);
}

/* The deselect: the item already removed, still listed with its parent and
 * visible, with its transitions. */
static void assert_deselect(const struct event *e, obs_scene_t *scene, obs_sceneitem_t *item, bool visible, bool show,
			    bool hide)
{
	assert_int_equal(e->kind, EV_DESELECT);
	assert_ptr_equal(e->scene, scene);
	assert_ptr_equal(e->item, item);
	assert_true(e->removed);
	assert_ptr_equal(e->parent, scene);
	assert_int_equal(e->visible, visible);
	assert_false(e->selected);
	assert_true(e->listed);
	assert_int_equal(e->show_transition, show);
	assert_int_equal(e->hide_transition, hide);
}

/* The item_remove: the old parent; the item removed, unselected, hidden,
 * unlisted and parentless, its transitions not yet cleared. */
static void assert_remove(const struct event *e, obs_scene_t *scene, obs_sceneitem_t *item, bool show, bool hide)
{
	assert_int_equal(e->kind, EV_REMOVE);
	assert_ptr_equal(e->scene, scene);
	assert_ptr_equal(e->item, item);
	assert_true(e->removed);
	assert_null(e->parent);
	assert_false(e->visible);
	assert_false(e->user_visible);
	assert_false(e->selected);
	assert_false(e->listed);
	assert_int_equal(e->show_transition, show);
	assert_int_equal(e->hide_transition, hide);
}

/* ------------------------------------------------------------------------ */
/* Cases                                                                     */

static void selected_visible_item_with_transitions(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("remove internal selected");
	obs_sceneitem_t *item = add_box(scene, "sri selected");
	obs_sceneitem_t *other = add_box(scene, "sri other");
	obs_sceneitem_select(item, true);
	give_transition(item, true, "sri show");
	give_transition(item, false, "sri hide");
	obs_sceneitem_addref(item);
	drain();

	events_reset();
	os_atomic_set_long(&destroyed, 0);
	watch(scene, true);
	obs_sceneitem_remove(item);
	watch(scene, false);
	drain();

	assert_int_equal(event_count, 2);
	assert_deselect(&events[0], scene, item, true, true, true);
	assert_remove(&events[1], scene, item, true, true);

	assert_true(item->removed);
	assert_null(item->parent);
	assert_false(obs_sceneitem_selected(item));
	assert_false(obs_sceneitem_visible(item));
	assert_false(os_atomic_load_bool(&item->visible));
	assert_null(item->show_transition);
	assert_null(item->hide_transition);
	/* detach_sceneitem() leaves the item's own links as they were. */
	assert_null(item->prev);
	assert_ptr_equal(item->next, other);
	assert_false(in_list(scene, item));
	assert_true(in_list(scene, other));
	assert_ptr_equal(scene->first_item, other);
	assert_null(other->prev);
	/* Both transitions, held only by the item, are released. */
	assert_int_equal(os_atomic_load_long(&destroyed), 2);

	obs_sceneitem_release(item);
	obs_scene_release(scene);
	drain();
}

static void hidden_unselected_item_only_signals_remove(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("remove internal hidden");
	obs_sceneitem_t *first = add_box(scene, "sri hidden first");
	obs_sceneitem_t *item = add_box(scene, "sri hidden");
	obs_sceneitem_t *last = add_box(scene, "sri hidden last");
	obs_sceneitem_set_visible(item, false);
	obs_sceneitem_addref(item);
	drain();

	events_reset();
	os_atomic_set_long(&destroyed, 0);
	watch(scene, true);
	obs_sceneitem_remove(item);
	watch(scene, false);
	drain();

	assert_int_equal(event_count, 1);
	assert_remove(&events[0], scene, item, false, false);

	assert_true(item->removed);
	assert_null(item->parent);
	assert_null(item->show_transition);
	assert_null(item->hide_transition);
	/* Detached from the middle: its neighbours are linked. */
	assert_ptr_equal(scene->first_item, first);
	assert_ptr_equal(first->next, last);
	assert_ptr_equal(last->prev, first);
	assert_int_equal(os_atomic_load_long(&destroyed), 0);

	obs_sceneitem_release(item);
	drain();
	assert_int_equal(os_atomic_load_long(&destroyed), 1);
	obs_scene_release(scene);
	drain();
}

static void group_item_goes_from_the_group_scene(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("remove internal group");
	obs_sceneitem_t *group = obs_scene_add_group2(scene, "sri group", false);
	assert_non_null(group);
	obs_scene_t *inner = obs_sceneitem_group_get_scene(group);
	assert_non_null(inner);
	obs_sceneitem_t *item = add_box(inner, "sri in group");
	obs_sceneitem_select(item, true);
	give_transition(item, true, "sri group show");
	obs_sceneitem_addref(item);
	drain();

	events_reset();
	os_atomic_set_long(&destroyed, 0);
	watch(scene, true);
	watch(inner, true);
	obs_sceneitem_remove(item);
	watch(inner, false);
	watch(scene, false);
	drain();

	/* Nothing on the outer scene. */
	assert_int_equal(event_count, 2);
	assert_deselect(&events[0], inner, item, true, true, false);
	assert_remove(&events[1], inner, item, true, false);

	assert_null(item->parent);
	assert_null(item->show_transition);
	assert_null(inner->first_item);
	assert_true(in_list(scene, group));
	assert_false(group->removed);
	assert_int_equal(os_atomic_load_long(&destroyed), 1);

	obs_sceneitem_release(item);
	obs_scene_release(scene);
	drain();
}

static void scene_destroy_unlinks_each_item(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("remove internal destroy");
	obs_sceneitem_t *a = add_box(scene, "sri destroy a");
	obs_sceneitem_t *b = add_box(scene, "sri destroy b");
	obs_sceneitem_select(a, true);
	give_transition(a, true, "sri destroy show");
	give_transition(a, false, "sri destroy hide");
	obs_sceneitem_set_visible(b, false);
	obs_sceneitem_select(b, false);
	drain();

	events_reset();
	os_atomic_set_long(&destroyed, 0);
	watch(scene, true);
	obs_scene_release(scene);
	drain();

	assert_int_equal(event_count, 3);
	assert_deselect(&events[0], scene, a, true, true, true);
	assert_remove(&events[1], scene, a, true, true);
	assert_remove(&events[2], scene, b, false, false);
	/* Two boxes and two transitions. */
	assert_int_equal(os_atomic_load_long(&destroyed), 4);
}

int main(void)
{
	obs_up = obs_startup("en-US", NULL, NULL);
	if (obs_up)
		register_box();
	else
		fprintf(stderr, "obs_startup failed, skipping\n");

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(selected_visible_item_with_transitions),
		cmocka_unit_test(hidden_unselected_item_only_signals_remove),
		cmocka_unit_test(group_item_goes_from_the_group_scene),
		cmocka_unit_test(scene_destroy_unlinks_each_item),
	};
	int failed = cmocka_run_group_tests(tests, NULL, NULL);
	if (obs_up)
		obs_shutdown();
	return failed;
}
