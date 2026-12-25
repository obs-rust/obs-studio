/* What happens to a scene item that leaves its scene while another call works
 * on it (#7737, #7738, #7739, #7740), on real scenes of a started libobs:
 *
 *   - an item leaves its scene once and gives up the scene's reference once,
 *     however many threads take it out: obs_sceneitem_remove(),
 *     obs_sceneitem_group_ungroup() and obs_scene_prune_sources();
 *   - a call that moves an item (into or out of a group, or in the order) and
 *     finds that the item left the scene before the lock was free does
 *     nothing;
 *   - obs_scene_insert_group() returns NULL and leaves no group behind when
 *     one of its items is gone;
 *   - an item moved into that group before obs_scene_insert_group() returns
 *     stays in it;
 *   - obs_scene_add() is safe when the new item is removed before it returns:
 *     no hotkey and no "rename" handler of that item stays behind, and
 *     "item_add" still gets an item that is alive;
 *   - ungrouping leaves out an item whose source was removed;
 *   - ungrouping is safe when a new item is removed while it is added or while
 *     its data is copied, and the items after it keep their place (#7814);
 *     and when the group or one of its items is removed meanwhile (#7852);
 *   - duplicating a scene is safe when a new item is removed while it is added
 *     or while its data is copied (#7853);
 *   - obs_sceneitem_set_visible() is safe when the item is removed when its
 *     show transition starts: no "item_visible" for an item with no scene.
 *
 * The calls that can be interrupted by a signal handler are: the handler does
 * what the other thread would do, on every run. The others have no such place,
 * so a second thread is let into the call while this thread holds the scene's
 * locks and changes the item, for many rounds. A round in which that thread
 * was too slow tests nothing, and cannot fail.
 *
 * The C reference fails every case but remove_against_a_move, most of them with
 * a crash (listed as intentional differences in rust/README.md), so they are
 * skipped there.
 *
 * An argument is a cmocka test filter: only the cases it matches run.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sched.h>
#include <signal.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_item_lifetimes_input"
#define TRANSITION_ID "scene_item_lifetimes_transition"
#define SKIP 77
#define MAX_ITEMS 8
#define ROUNDS 200
#define YIELDS 50

static bool obs_up;

/* cmocka goes on after a crash, but a crash here leaves a scene's locks held,
 * so the next case would hang: let the crash end the process. */
#ifndef _WIN32
static struct sigaction crash_action;

static void save_crash_action(void)
{
	sigaction(SIGSEGV, NULL, &crash_action);
}

static void end_on_crash(void)
{
	sigaction(SIGSEGV, &crash_action, NULL);
}
#else
static void save_crash_action(void) {}
static void end_on_crash(void) {}
#endif

/* CMake builds the C reference in libobs-c-reference, the Cargo pass of Tier 2
 * in cargo-native-core/obs-c-reference (#7949): match the part they share. */
static bool env_has_c_reference(const char *name)
{
	const char *val = getenv(name);
	return val && strstr(val, "obs-c-reference") != NULL;
}

static bool running_c_reference(void)
{
	return env_has_c_reference("LD_LIBRARY_PATH") || env_has_c_reference("DYLD_FRAMEWORK_PATH") ||
	       env_has_c_reference("PATH");
}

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
	return "lifetimes input";
}

static void *input_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void input_destroy(void *data)
{
	(void)data;
}

static uint32_t input_size(void *data)
{
	(void)data;
	return 16;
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

static struct list list_of(obs_scene_t *scene)
{
	struct list l = {0};
	obs_scene_enum_items(scene, list_item, &l);
	return l;
}

static obs_source_t *new_input(const char *name)
{
	obs_source_t *input = obs_source_create(INPUT_ID, name, NULL, NULL);
	assert_non_null(input);
	return input;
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

/* The scene's canvas holds a reference until the scene is removed. */
static void assert_last_scene(obs_scene_t *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_remove(source);
	assert_last_source(source);
}

static bool count_hotkey(void *data, obs_hotkey_id id, obs_hotkey_t *key)
{
	(void)id;
	(void)key;
	++*(int *)data;
	return true;
}

static int hotkeys(void)
{
	int count = 0;
	obs_enum_hotkeys(count_hotkey, &count);
	return count;
}

struct events {
	int added;
	int removed;
	/* The scene of the last item "item_add" passed, read from the item. */
	obs_scene_t *added_scene;
};

static void on_item_add(void *data, calldata_t *cd)
{
	struct events *e = data;
	obs_sceneitem_t *item = calldata_ptr(cd, "item");
	e->added++;
	e->added_scene = obs_sceneitem_get_scene(item);
}

static void on_item_remove(void *data, calldata_t *cd)
{
	(void)cd;
	struct events *e = data;
	e->removed++;
}

static void watch(obs_scene_t *scene, struct events *e)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	memset(e, 0, sizeof(*e));
	signal_handler_connect(handler, "item_add", on_item_add, e);
	signal_handler_connect(handler, "item_remove", on_item_remove, e);
}

static void unwatch(obs_scene_t *scene, struct events *e)
{
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_disconnect(handler, "item_add", on_item_add, e);
	signal_handler_disconnect(handler, "item_remove", on_item_remove, e);
}

/* ------------------------------------------------------------------------- */
/* obs_scene_add() (#7740) */

/* Removes the only item of `scene` when it registers its hotkeys. */
struct add_hook {
	obs_scene_t *scene;
	int calls;
};

static void remove_in_hotkey_register(void *data, calldata_t *cd)
{
	(void)cd;
	struct add_hook *hook = data;
	if (hook->calls++)
		return;
	struct list l = list_of(hook->scene);
	assert_int_equal(l.count, 1);
	obs_sceneitem_remove(l.items[0]);
}

static void add_with_the_item_removed_before_it_returns(void **state)
{
	(void)state;
	end_on_crash();
	obs_scene_t *scene = obs_scene_create("lifetimes add");
	obs_source_t *input = new_input("lifetimes add input");
	int before = hotkeys();
	struct events e;
	watch(scene, &e);

	struct add_hook hook = {.scene = scene};
	signal_handler_connect(obs_get_signal_handler(), "hotkey_register", remove_in_hotkey_register, &hook);
	obs_scene_add(scene, input);
	signal_handler_disconnect(obs_get_signal_handler(), "hotkey_register", remove_in_hotkey_register, &hook);

	assert_true(hook.calls > 0);
	assert_int_equal(list_of(scene).count, 0);
	assert_int_equal(hotkeys(), before);
	assert_int_equal(e.added, 1);
	assert_null(e.added_scene);
	assert_int_equal(e.removed, 1);

	/* Reaches a "rename" handler that was left behind. */
	obs_source_set_name(input, "lifetimes add input renamed");

	unwatch(scene, &e);
	assert_last_source(input);
	assert_last_scene(scene);
}

/* ------------------------------------------------------------------------- */
/* obs_scene_insert_group() (#7739) */

enum leave {
	LEAVE_REMOVED,
	LEAVE_FOR_GROUP,
};

/* Takes `item` out of its scene when the new group's source is created. */
struct insert_hook {
	enum leave how;
	obs_sceneitem_t *item;
	obs_sceneitem_t *group;
	int calls;
};

static void leave_in_source_create(void *data, calldata_t *cd)
{
	(void)cd;
	struct insert_hook *hook = data;
	if (hook->calls++)
		return;
	if (hook->how == LEAVE_REMOVED)
		obs_sceneitem_remove(hook->item);
	else
		obs_sceneitem_group_add_item(hook->group, hook->item);
}

/* Groups three items of a scene, of which number `gone` leaves meanwhile. */
static void insert_group_without_item(enum leave how, int gone)
{
	static const char *const names[] = {"lifetimes insert 0", "lifetimes insert 1", "lifetimes insert 2"};
	obs_scene_t *scene = obs_scene_create("lifetimes insert");
	obs_source_t *inputs[3];
	obs_sceneitem_t *items[3];
	for (int i = 0; i < 3; i++) {
		inputs[i] = new_input(names[i]);
		items[i] = obs_scene_add(scene, inputs[i]);
		obs_sceneitem_addref(items[i]);
	}
	obs_sceneitem_t *other = obs_scene_add_group(scene, "lifetimes insert other");
	int before = hotkeys();
	struct events e;
	watch(scene, &e);

	struct insert_hook hook = {.how = how, .item = items[gone], .group = other};
	signal_handler_connect(obs_get_signal_handler(), "source_create", leave_in_source_create, &hook);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes insert group", items, 3);
	signal_handler_disconnect(obs_get_signal_handler(), "source_create", leave_in_source_create, &hook);

	assert_true(hook.calls > 0);
	assert_null(group);
	assert_int_equal(e.added, 0);
	assert_int_equal(e.removed, how == LEAVE_REMOVED ? 1 : 0);
	drain();
	assert_null(obs_get_source_by_name("lifetimes insert group"));

	/* The others are where they were. */
	struct list l = list_of(scene);
	assert_int_equal(l.count, 3);
	for (int i = 0, at = 0; i < 3; i++) {
		if (i == gone)
			continue;
		assert_ptr_equal(l.items[at++], items[i]);
		assert_ptr_equal(obs_sceneitem_get_scene(items[i]), scene);
	}
	assert_ptr_equal(l.items[2], other);
	assert_int_equal(list_of(obs_sceneitem_group_get_scene(other)).count, how == LEAVE_REMOVED ? 0 : 1);
	assert_ptr_equal(obs_sceneitem_get_scene(items[gone]),
			 how == LEAVE_REMOVED ? NULL : obs_sceneitem_group_get_scene(other));

	unwatch(scene, &e);
	for (int i = 0; i < 3; i++)
		obs_sceneitem_release(items[i]);
	assert_int_equal(hotkeys(), how == LEAVE_REMOVED ? before - 2 : before);

	assert_last_scene(scene);
	for (int i = 0; i < 3; i++)
		assert_last_source(inputs[i]);
}

static void insert_group_with_an_item_removed(void **state)
{
	(void)state;
	end_on_crash();
	for (int gone = 0; gone < 3; gone++)
		insert_group_without_item(LEAVE_REMOVED, gone);
}

static void insert_group_with_an_item_moved(void **state)
{
	(void)state;
	end_on_crash();
	for (int gone = 0; gone < 3; gone++)
		insert_group_without_item(LEAVE_FOR_GROUP, gone);
}

/* Moves `item` into the new group, the only one of the scene, when the group's
 * item registers its hotkeys. */
struct join_hook {
	obs_scene_t *scene;
	obs_sceneitem_t *item;
	obs_sceneitem_t *gone;
	int calls;
};

static void join_in_hotkey_register(void *data, calldata_t *cd)
{
	(void)cd;
	struct join_hook *hook = data;
	if (hook->calls++)
		return;
	struct list l = list_of(hook->scene);
	for (int i = 0; i < l.count; i++) {
		if (obs_sceneitem_is_group(l.items[i]))
			obs_sceneitem_group_add_item(l.items[i], hook->item);
	}
	obs_sceneitem_remove(hook->gone);
}

/* Also with `gone`, one of the items to group is removed. */
static void insert_group_joined(bool gone)
{
	obs_scene_t *scene = obs_scene_create("lifetimes join");
	obs_source_t *input = new_input("lifetimes join input");
	obs_source_t *joins = new_input("lifetimes join joins");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_t *joining = obs_scene_add(scene, joins);
	obs_sceneitem_addref(item);

	struct join_hook hook = {.scene = scene, .item = joining, .gone = gone ? item : NULL};
	signal_handler_connect(obs_get_signal_handler(), "hotkey_register", join_in_hotkey_register, &hook);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes join group", &item, 1);
	signal_handler_disconnect(obs_get_signal_handler(), "hotkey_register", join_in_hotkey_register, &hook);

	assert_true(hook.calls > 0);
	struct list outer = list_of(scene);
	assert_int_equal(outer.count, 1);
	assert_ptr_equal(group, gone ? NULL : outer.items[0]);
	struct list inner = list_of(obs_sceneitem_group_get_scene(outer.items[0]));
	assert_int_equal(inner.count, gone ? 1 : 2);
	assert_ptr_equal(inner.items[inner.count - 1], joining);
	if (!gone)
		assert_ptr_equal(inner.items[0], item);

	obs_sceneitem_release(item);
	assert_last_scene(scene);
	assert_last_source(input);
	assert_last_source(joins);
}

static void insert_group_with_an_item_joining(void **state)
{
	(void)state;
	end_on_crash();
	insert_group_joined(false);
	insert_group_joined(true);
}

/* ------------------------------------------------------------------------- */
/* obs_sceneitem_group_ungroup() (#7737) */

/* Ungroups a group of `count` items between two others, with the source of
 * each item of the mask `gone` removed. */
static void ungroup_without_sources(int count, unsigned gone)
{
	static const char *const names[] = {"lifetimes ungroup 0", "lifetimes ungroup 1", "lifetimes ungroup 2"};
	obs_scene_t *scene = obs_scene_create("lifetimes ungroup");
	obs_source_t *edge = new_input("lifetimes ungroup edge");
	obs_source_t *inputs[3];
	obs_sceneitem_t *items[3];

	obs_sceneitem_t *first = obs_scene_add(scene, edge);
	for (int i = 0; i < count; i++) {
		inputs[i] = new_input(names[i]);
		items[i] = obs_scene_add(scene, inputs[i]);
	}
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes ungroup group", items, (size_t)count);
	assert_non_null(group);
	obs_sceneitem_t *last = obs_scene_add(scene, edge);

	for (int i = 0; i < count; i++) {
		if (gone & (1u << i))
			obs_source_remove(inputs[i]);
	}
	obs_sceneitem_group_ungroup(group);

	struct list l = list_of(scene);
	int at = 0;
	assert_ptr_equal(l.items[at++], first);
	for (int i = 0; i < count; i++) {
		if (!(gone & (1u << i)))
			assert_ptr_equal(obs_sceneitem_get_source(l.items[at++]), inputs[i]);
	}
	assert_ptr_equal(l.items[at++], last);
	assert_int_equal(l.count, at);

	for (int i = 0; i < count; i++) {
		if (gone & (1u << i))
			assert_last_source(inputs[i]);
	}
	assert_last_scene(scene);
	for (int i = 0; i < count; i++) {
		if (!(gone & (1u << i)))
			assert_last_source(inputs[i]);
	}
	assert_last_source(edge);
}

static void ungroup_with_removed_sources(void **state)
{
	(void)state;
	end_on_crash();
	ungroup_without_sources(1, 1);
	for (unsigned gone = 1; gone < 8; gone++)
		ungroup_without_sources(3, gone);
}

/* Removes the item after the group, the one the ungroup is adding, when it
 * registers its hotkeys. */
struct ungroup_add_hook {
	obs_scene_t *scene;
	obs_sceneitem_t *after;
	/* Which of the ungroup's adds loses its item. */
	int remove_at;
	int adds;
	obs_sceneitem_t *seen;
	int removed;
};

static void remove_ungrouped_in_hotkey_register(void *data, calldata_t *cd)
{
	(void)cd;
	struct ungroup_add_hook *hook = data;
	struct list l = list_of(hook->scene);
	int at = 0;
	while (at < l.count && l.items[at] != hook->after)
		at++;
	/* The item before the last one, which stays last. */
	obs_sceneitem_t *added = l.count - 2 > at ? l.items[l.count - 2] : NULL;
	/* Two hotkeys for each item. */
	if (!added || added == hook->seen)
		return;
	hook->seen = added;
	if (hook->adds++ == hook->remove_at) {
		obs_sceneitem_remove(added);
		hook->removed++;
	}
}

/* Removes the new item when the copy locks it, after its hotkeys are set. */
static void remove_in_item_locked(void *data, calldata_t *cd)
{
	struct ungroup_add_hook *hook = data;
	obs_sceneitem_remove(calldata_ptr(cd, "item"));
	hook->removed++;
}

/* The ungroup adds each item after the one before it. With `in_copy` the item
 * is removed while its data is copied, otherwise while it is added. */
static void ungroup_removing_a_new_item(bool in_copy)
{
	for (int gone = 0; gone < 2; gone++) {
		obs_scene_t *scene = obs_scene_create("lifetimes chain");
		obs_source_t *edge = new_input("lifetimes chain edge");
		obs_source_t *inputs[2] = {new_input("lifetimes chain 0"), new_input("lifetimes chain 1")};
		obs_sceneitem_t *items[2];
		obs_sceneitem_t *first = obs_scene_add(scene, edge);
		for (int i = 0; i < 2; i++)
			items[i] = obs_scene_add(scene, inputs[i]);
		obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes chain group", items, 2);
		assert_non_null(group);
		obs_sceneitem_t *last = obs_scene_add(scene, edge);
		if (in_copy)
			obs_sceneitem_set_locked(items[gone], true);
		int before = hotkeys();

		struct ungroup_add_hook hook = {.scene = scene, .after = group, .remove_at = gone};
		signal_handler_t *handler = in_copy ? obs_source_get_signal_handler(obs_scene_get_source(scene))
						    : obs_get_signal_handler();
		const char *signal = in_copy ? "item_locked" : "hotkey_register";
		signal_callback_t remove = in_copy ? remove_in_item_locked : remove_ungrouped_in_hotkey_register;
		signal_handler_connect(handler, signal, remove, &hook);
		obs_sceneitem_group_ungroup(group);
		signal_handler_disconnect(handler, signal, remove, &hook);

		assert_int_equal(hook.removed, 1);
		struct list l = list_of(scene);
		assert_int_equal(l.count, 3);
		assert_ptr_equal(l.items[0], first);
		assert_ptr_equal(obs_sceneitem_get_source(l.items[1]), inputs[!gone]);
		assert_ptr_equal(l.items[2], last);

		assert_last_source(inputs[gone]);
		/* The group's own hotkeys and those of its two items are gone, and
		 * one item has new ones. */
		assert_int_equal(hotkeys(), before - 4);
		assert_last_scene(scene);
		assert_last_source(inputs[!gone]);
		assert_last_source(edge);
	}
}

static void ungroup_with_a_new_item_removed_in_its_add(void **state)
{
	(void)state;
	end_on_crash();
	ungroup_removing_a_new_item(false);
}

static void ungroup_with_a_new_item_removed_in_its_copy(void **state)
{
	(void)state;
	end_on_crash();
	ungroup_removing_a_new_item(true);
}

enum ungroup_loses {
	LOSES_GROUP,
	/* The item being put back, or the one after it. */
	LOSES_THIS,
	LOSES_NEXT,
};

struct ungroup_loss_hook {
	obs_sceneitem_t *item;
	int calls;
};

static void remove_once(void *data, calldata_t *cd)
{
	(void)cd;
	struct ungroup_loss_hook *hook = data;
	if (!hook->calls++)
		obs_sceneitem_remove(hook->item);
}

/* The group, or one of its items, is removed while the ungroup adds the first
 * new item. */
static void ungroup_losing(enum ungroup_loses what)
{
	end_on_crash();
	obs_scene_t *scene = obs_scene_create("lifetimes loss");
	obs_source_t *edge = new_input("lifetimes loss edge");
	obs_source_t *inputs[3] = {new_input("lifetimes loss 0"), new_input("lifetimes loss 1"),
				   new_input("lifetimes loss 2")};
	obs_sceneitem_t *items[3];
	obs_sceneitem_t *first = obs_scene_add(scene, edge);
	for (int i = 0; i < 3; i++)
		items[i] = obs_scene_add(scene, inputs[i]);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes loss group", items, 3);
	assert_non_null(group);
	obs_sceneitem_t *last = obs_scene_add(scene, edge);
	struct events e;
	watch(scene, &e);

	struct ungroup_loss_hook hook = {.item = what == LOSES_GROUP ? group : items[what == LOSES_NEXT]};
	signal_handler_connect(obs_get_signal_handler(), "hotkey_register", remove_once, &hook);
	obs_sceneitem_group_ungroup(group);
	signal_handler_disconnect(obs_get_signal_handler(), "hotkey_register", remove_once, &hook);
	assert_true(hook.calls > 0);

	/* A removed group keeps the items that were not put back yet. */
	bool back[3] = {true, what == LOSES_THIS, what != LOSES_GROUP};
	struct list l = list_of(scene);
	int at = 0;
	assert_ptr_equal(l.items[at++], first);
	for (int i = 0; i < 3; i++) {
		if (back[i])
			assert_ptr_equal(obs_sceneitem_get_source(l.items[at++]), inputs[i]);
	}
	assert_ptr_equal(l.items[at++], last);
	assert_int_equal(l.count, at);

	unwatch(scene, &e);
	for (int i = 0; i < 3; i++) {
		if (!back[i])
			assert_last_source(inputs[i]);
	}
	assert_last_scene(scene);
	for (int i = 0; i < 3; i++) {
		if (back[i])
			assert_last_source(inputs[i]);
	}
	assert_last_source(edge);
}

static void ungroup_with_the_group_removed_in_an_add(void **state)
{
	(void)state;
	ungroup_losing(LOSES_GROUP);
}

static void ungroup_with_this_item_removed_in_an_add(void **state)
{
	(void)state;
	ungroup_losing(LOSES_THIS);
}

static void ungroup_with_the_next_item_removed_in_an_add(void **state)
{
	(void)state;
	ungroup_losing(LOSES_NEXT);
}

/* obs_scene_duplicate(): the new scene is announced before its items. */
struct duplicate_hook {
	const char *signal;
	int remove_at;
	int calls;
	obs_source_t *seen;
};

#define COPY_NAME "lifetimes duplicate copy"

static void remove_from_the_copy(void *data, calldata_t *cd)
{
	struct duplicate_hook *hook = data;
	if (hook->calls++ == hook->remove_at)
		obs_sceneitem_remove(calldata_ptr(cd, "item"));
}

static void watch_the_copy(void *data, calldata_t *cd)
{
	struct duplicate_hook *hook = data;
	obs_source_t *source = calldata_ptr(cd, "source");
	if (strcmp(obs_source_get_name(source), COPY_NAME) != 0)
		return;
	hook->seen = source;
	signal_handler_connect(obs_source_get_signal_handler(source), hook->signal, remove_from_the_copy, hook);
}

/* A new item is removed as it is announced, or while its data is copied (it is
 * locked then). */
static void duplicate_losing_a_new_item(const char *signal)
{
	end_on_crash();
	for (int gone = 0; gone < 2; gone++) {
		obs_scene_t *scene = obs_scene_create("lifetimes duplicate");
		obs_source_t *inputs[2] = {new_input("lifetimes duplicate 0"), new_input("lifetimes duplicate 1")};
		for (int i = 0; i < 2; i++)
			obs_sceneitem_set_locked(obs_scene_add(scene, inputs[i]), true);

		struct duplicate_hook hook = {.signal = signal, .remove_at = gone};
		signal_handler_connect(obs_get_signal_handler(), "source_create", watch_the_copy, &hook);
		obs_scene_t *copy = obs_scene_duplicate(scene, COPY_NAME, OBS_SCENE_DUP_REFS);
		signal_handler_disconnect(obs_get_signal_handler(), "source_create", watch_the_copy, &hook);

		assert_non_null(copy);
		assert_ptr_equal(hook.seen, obs_scene_get_source(copy));
		assert_int_equal(hook.calls, 2);
		signal_handler_disconnect(obs_source_get_signal_handler(hook.seen), signal, remove_from_the_copy,
					  &hook);
		struct list l = list_of(copy);
		assert_int_equal(l.count, 1);
		assert_ptr_equal(obs_sceneitem_get_source(l.items[0]), inputs[!gone]);
		assert_true(obs_sceneitem_locked(l.items[0]));

		assert_last_scene(copy);
		assert_last_scene(scene);
		for (int i = 0; i < 2; i++)
			assert_last_source(inputs[i]);
	}
}

static void duplicate_with_a_new_item_removed_in_its_add(void **state)
{
	(void)state;
	duplicate_losing_a_new_item("item_add");
}

static void duplicate_with_a_new_item_removed_in_its_copy(void **state)
{
	(void)state;
	duplicate_losing_a_new_item("item_locked");
}

/* Removes the group when its "item_remove" fires, before the ungroup has the
 * scene's locks. */
struct ungroup_hook {
	obs_sceneitem_t *group;
	bool ungroup;
	int calls;
};

static void group_leaves_in_item_remove(void *data, calldata_t *cd)
{
	struct ungroup_hook *hook = data;
	if (calldata_ptr(cd, "item") != hook->group || hook->calls++)
		return;
	if (hook->ungroup)
		obs_sceneitem_group_ungroup(hook->group);
	else
		obs_sceneitem_remove(hook->group);
}

static void ungroup_with_the_group_gone(void **state)
{
	(void)state;
	end_on_crash();
	for (int ungroup = 0; ungroup < 2; ungroup++) {
		obs_scene_t *scene = obs_scene_create("lifetimes gone");
		obs_source_t *input = new_input("lifetimes gone input");
		obs_sceneitem_t *item = obs_scene_add(scene, input);
		obs_sceneitem_t *group = obs_scene_insert_group(scene, "lifetimes gone group", &item, 1);
		obs_sceneitem_addref(group);

		struct ungroup_hook hook = {.group = group, .ungroup = ungroup};
		signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
		signal_handler_connect(handler, "item_remove", group_leaves_in_item_remove, &hook);
		obs_sceneitem_group_ungroup(group);
		signal_handler_disconnect(handler, "item_remove", group_leaves_in_item_remove, &hook);

		assert_int_equal(hook.calls, 2);
		assert_null(obs_sceneitem_get_scene(group));
		/* Removed with its item, or ungrouped once. */
		assert_int_equal(list_of(scene).count, ungroup);

		/* A group with no scene is left alone. */
		obs_sceneitem_group_ungroup(group);
		obs_sceneitem_remove(group);

		obs_sceneitem_release(group);
		assert_last_scene(scene);
		assert_last_source(input);
	}
}

/* ------------------------------------------------------------------------- */
/* obs_sceneitem_set_visible() (#7738) */

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "lifetimes transition";
}

static void transition_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static bool transition_audio(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio_output, uint32_t mixers,
			     size_t channels, size_t sample_rate)
{
	(void)data;
	(void)ts_out;
	(void)audio_output;
	(void)mixers;
	(void)channels;
	(void)sample_rate;
	return false;
}

static void remove_in_transition_start(void *data, calldata_t *cd)
{
	(void)cd;
	obs_sceneitem_remove(data);
}

static void on_item_visible(void *data, calldata_t *cd)
{
	(void)cd;
	++*(int *)data;
}

static void show_with_the_item_removed(void **state)
{
	(void)state;
	end_on_crash();
	obs_scene_t *scene = obs_scene_create("lifetimes show");
	obs_source_t *input = new_input("lifetimes show input");
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_addref(item);
	obs_sceneitem_set_visible(item, false);
	obs_source_t *transition = obs_source_create(TRANSITION_ID, "lifetimes show transition", NULL, NULL);
	assert_non_null(transition);
	obs_sceneitem_set_transition(item, true, transition);

	int visible = 0;
	signal_handler_t *handler = obs_source_get_signal_handler(obs_scene_get_source(scene));
	signal_handler_connect(handler, "item_visible", on_item_visible, &visible);
	signal_handler_t *start = obs_source_get_signal_handler(transition);
	signal_handler_connect(start, "transition_start", remove_in_transition_start, item);
	obs_sceneitem_set_visible(item, true);
	signal_handler_disconnect(start, "transition_start", remove_in_transition_start, item);
	signal_handler_disconnect(handler, "item_visible", on_item_visible, &visible);

	assert_null(obs_sceneitem_get_scene(item));
	assert_int_equal(visible, 0);
	assert_int_equal(list_of(scene).count, 0);

	obs_sceneitem_release(item);
	assert_last_scene(scene);
	assert_last_source(transition);
	assert_last_source(input);
}

/* ------------------------------------------------------------------------- */
/* Two threads (#7738) */

struct race {
	obs_scene_t *scene;
	obs_sceneitem_t *group;
	obs_sceneitem_t *item;
	obs_sceneitem_t *inserted;
	const struct race_case *race;
	volatile bool locked;
	volatile bool entered;
};

struct race_case {
	/* On the other thread, which waits for the scene's locks. */
	void (*waits)(struct race *r);
	/* On this thread, which holds them. */
	void (*wins)(struct race *r);
	/* The item starts in the group. */
	bool in_group;
};

static void do_remove(struct race *r)
{
	obs_sceneitem_remove(r->item);
}

static void do_prune(struct race *r)
{
	obs_source_remove(obs_sceneitem_get_source(r->item));
	obs_scene_prune_sources(r->scene);
}

static void do_group_add(struct race *r)
{
	obs_sceneitem_group_add_item(r->group, r->item);
}

static void do_group_remove(struct race *r)
{
	obs_sceneitem_group_remove_item(r->group, r->item);
}

static void do_remove_group(struct race *r)
{
	obs_sceneitem_remove(r->group);
}

static void do_ungroup(struct race *r)
{
	obs_sceneitem_group_ungroup(r->group);
}

static void do_insert_group(struct race *r)
{
	r->inserted = obs_scene_insert_group(r->scene, "lifetimes race inserted", &r->item, 1);
}

static void do_move_up(struct race *r)
{
	obs_sceneitem_set_order(r->item, OBS_ORDER_MOVE_UP);
}

static void do_move_to_bottom(struct race *r)
{
	obs_sceneitem_set_order_position(r->item, 0);
}

static void *race_thread(void *data)
{
	struct race *r = data;
	while (!os_atomic_load_bool(&r->locked))
		sched_yield();
	os_atomic_set_bool(&r->entered, true);
	r->race->waits(r);
	return NULL;
}

static void race_locked(void *data, obs_scene_t *scene)
{
	(void)scene;
	struct race *r = data;
	os_atomic_set_bool(&r->locked, true);
	while (!os_atomic_load_bool(&r->entered))
		sched_yield();
	for (int i = 0; i < YIELDS; i++)
		sched_yield();
	r->race->wins(r);
}

/* An item between two others and an empty group, or in the group. Whether the
 * item is in no scene afterwards. */
static bool race_round(const struct race_case *c)
{
	obs_scene_t *scene = obs_scene_create("lifetimes race");
	obs_source_t *edge = new_input("lifetimes race edge");
	obs_source_t *input = new_input("lifetimes race input");

	obs_sceneitem_t *first = obs_scene_add(scene, edge);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	obs_sceneitem_addref(item);
	obs_sceneitem_t *last = obs_scene_add(scene, edge);
	obs_sceneitem_t *group = obs_scene_add_group(scene, "lifetimes race group");
	obs_sceneitem_addref(group);
	if (c->in_group)
		obs_sceneitem_group_add_item(group, item);

	struct race r = {.scene = scene, .group = group, .item = item, .race = c};
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, race_thread, &r), 0);
	obs_scene_atomic_update(scene, race_locked, &r);
	pthread_join(thread, NULL);

	bool gone = obs_sceneitem_get_scene(item) == NULL;

	/* The others are still there, in their order. */
	struct list l = list_of(scene);
	int at_first = -1, at_last = -1;
	for (int i = 0; i < l.count; i++) {
		at_first = l.items[i] == first ? i : at_first;
		at_last = l.items[i] == last ? i : at_last;
	}
	assert_true(at_first >= 0 && at_first < at_last);

	obs_sceneitem_release(item);
	obs_sceneitem_release(group);
	assert_last_scene(scene);
	assert_last_source(input);
	assert_last_source(edge);
	return gone;
}

/* In how many of the rounds the item was in no scene afterwards. */
static int race(const struct race_case *c)
{
	int gone = 0;
	for (int i = 0; i < ROUNDS; i++)
		gone += race_round(c);
	return gone;
}

static void remove_against_remove(void **state)
{
	(void)state;
	end_on_crash();
	assert_int_equal(race(&(struct race_case){.waits = do_remove, .wins = do_remove}), ROUNDS);
}

static void remove_against_prune(void **state)
{
	(void)state;
	end_on_crash();
	assert_int_equal(race(&(struct race_case){.waits = do_remove, .wins = do_prune}), ROUNDS);
	assert_int_equal(race(&(struct race_case){.waits = do_remove, .wins = do_prune, .in_group = true}), ROUNDS);
}

/* The item is in another scene when the lock is free: it is removed there. A
 * removal that starts in the middle of the move finds an item with no scene and
 * does nothing, so not every round has to end with the item gone. */
static void remove_against_a_move(void **state)
{
	(void)state;
	end_on_crash();
	assert_true(race(&(struct race_case){.waits = do_remove, .wins = do_group_add}) >= ROUNDS / 2);
	assert_true(race(&(struct race_case){.waits = do_remove, .wins = do_insert_group}) >= ROUNDS / 2);
}

static void moves_against_remove(void **state)
{
	(void)state;
	end_on_crash();
	assert_int_equal(race(&(struct race_case){.waits = do_group_add, .wins = do_remove}), ROUNDS);
	assert_int_equal(race(&(struct race_case){.waits = do_group_remove, .wins = do_remove, .in_group = true}),
			 ROUNDS);
	assert_int_equal(race(&(struct race_case){.waits = do_insert_group, .wins = do_remove}), ROUNDS);
	assert_int_equal(race(&(struct race_case){.waits = do_move_up, .wins = do_remove}), ROUNDS);
	assert_int_equal(race(&(struct race_case){.waits = do_move_to_bottom, .wins = do_remove}), ROUNDS);
}

static void moves_against_the_group_leaving(void **state)
{
	(void)state;
	end_on_crash();
	race(&(struct race_case){.waits = do_group_add, .wins = do_remove_group});
	race(&(struct race_case){.waits = do_group_remove, .wins = do_remove_group, .in_group = true});
	race(&(struct race_case){.waits = do_ungroup, .wins = do_remove_group, .in_group = true});
	race(&(struct race_case){.waits = do_ungroup, .wins = do_ungroup, .in_group = true});
	race(&(struct race_case){.waits = do_remove_group, .wins = do_ungroup, .in_group = true});
}

/* ------------------------------------------------------------------------- */

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (running_c_reference()) {
		fprintf(stderr, "skipped: libobs-c-reference fails these cases\n");
		exit(SKIP);
	}
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup() failed (no display?)\n");
		exit(SKIP);
	}
	static struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = input_create,
		.destroy = input_destroy,
		.get_width = input_size,
		.get_height = input_size,
	};
	obs_register_source(&input);
	static struct obs_source_info transition = {
		.id = TRANSITION_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = transition_name,
		.create = input_create,
		.destroy = input_destroy,
		.video_render = transition_render,
		.audio_render = transition_audio,
	};
	obs_register_source(&transition);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(int argc, char **argv)
{
	save_crash_action();
	if (argc > 1)
		cmocka_set_test_filter(argv[1]);
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(add_with_the_item_removed_before_it_returns),
		cmocka_unit_test(insert_group_with_an_item_removed),
		cmocka_unit_test(insert_group_with_an_item_moved),
		cmocka_unit_test(insert_group_with_an_item_joining),
		cmocka_unit_test(ungroup_with_removed_sources),
		cmocka_unit_test(ungroup_with_a_new_item_removed_in_its_add),
		cmocka_unit_test(ungroup_with_a_new_item_removed_in_its_copy),
		cmocka_unit_test(ungroup_with_the_group_removed_in_an_add),
		cmocka_unit_test(ungroup_with_this_item_removed_in_an_add),
		cmocka_unit_test(ungroup_with_the_next_item_removed_in_an_add),
		cmocka_unit_test(duplicate_with_a_new_item_removed_in_its_add),
		cmocka_unit_test(duplicate_with_a_new_item_removed_in_its_copy),
		cmocka_unit_test(ungroup_with_the_group_gone),
		cmocka_unit_test(show_with_the_item_removed),
		cmocka_unit_test(remove_against_remove),
		cmocka_unit_test(remove_against_prune),
		cmocka_unit_test(remove_against_a_move),
		cmocka_unit_test(moves_against_remove),
		cmocka_unit_test(moves_against_the_group_leaving),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
