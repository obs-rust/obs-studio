/* Characterizes how a scene item is linked into and out of its scene's item
 * list (#7338): detach_sceneitem() and attach_sceneitem(), which
 * obs_sceneitem_set_order(), obs_sceneitem_set_order_position(),
 * obs_sceneitem_group_add_item(), obs_sceneitem_group_remove_item(),
 * obs_sceneitem_group_ungroup(), obs_scene_insert_group() and
 * obs_sceneitem_remove() run, on real scenes of a started libobs (no
 * graphics). After every step the whole list is checked from the scene's
 * first item: each item's parent is the scene, each next's prev is the item
 * before it, the first has no prev and the last no next, in the expected
 * order (bottom first):
 *
 *   - moving an item up, down, to the top and to the bottom, at both ends
 *     and in the middle, and to every position;
 *   - an item moved into a group goes to the bottom of the group's scene,
 *     empty or not, and back to the bottom of the scene when removed;
 *   - removing the bottom, a middle and the top item relinks its neighbours
 *     (or the scene's first item) and leaves the removed item with no
 *     parent but its old prev and next;
 *   - ungrouping and grouping with obs_scene_insert_group() take the items
 *     out of the list they were in.
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_item_link_input"
#define SKIP 77

static const char *input_name(void *type_data)
{
	(void)type_data;
	return "item link input";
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

/* The scene's list, walked from its first item, is exactly `expected`
 * (bottom first) and doubly linked to `scene`. */
static void assert_list(obs_scene_t *scene, obs_sceneitem_t *const *expected, size_t count)
{
	struct obs_scene_item *prev = NULL;
	struct obs_scene_item *item = scene->first_item;
	size_t idx = 0;

	while (item) {
		if (idx >= count) {
			fprintf(stderr, "more than %zu items\n", count);
			fail();
		}
		if (item != expected[idx]) {
			fprintf(stderr, "item %zu is not the expected one\n", idx);
			fail();
		}
		assert_ptr_equal(item->parent, scene);
		assert_ptr_equal(item->prev, prev);
		prev = item;
		item = item->next;
		idx++;
	}
	assert_int_equal(idx, count);
}

static obs_sceneitem_t *add_input(obs_scene_t *scene, const char *name)
{
	obs_source_t *input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(input);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_source_release(input);
	return item;
}

/* Up, down, top and bottom at both ends and in the middle. */
static void set_order_relinks(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-order");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-order-a");
	obs_sceneitem_t *b = add_input(scene, "item-link-order-b");
	obs_sceneitem_t *c = add_input(scene, "item-link-order-c");
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_UP);
	assert_list(scene, (obs_sceneitem_t *[]){b, a, c}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_UP);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, a}, 3);

	/* At the top already: nothing moves. */
	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_UP);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, a}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_DOWN);
	assert_list(scene, (obs_sceneitem_t *[]){b, a, c}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_DOWN);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c}, 3);

	/* At the bottom already: nothing moves. */
	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_DOWN);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c}, 3);

	obs_sceneitem_set_order(b, OBS_ORDER_MOVE_TOP);
	assert_list(scene, (obs_sceneitem_t *[]){a, c, b}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_TOP);
	assert_list(scene, (obs_sceneitem_t *[]){c, b, a}, 3);

	obs_sceneitem_set_order(b, OBS_ORDER_MOVE_BOTTOM);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, a}, 3);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_BOTTOM);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c}, 3);

	obs_scene_release(scene);
	drain();
}

/* Two items swap every way; one item never moves. */
static void set_order_small_lists(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-small");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-small-a");

	for (int movement = OBS_ORDER_MOVE_UP; movement <= OBS_ORDER_MOVE_BOTTOM; movement++) {
		obs_sceneitem_set_order(a, (enum obs_order_movement)movement);
		assert_list(scene, (obs_sceneitem_t *[]){a}, 1);
	}

	obs_sceneitem_t *b = add_input(scene, "item-link-small-b");
	assert_list(scene, (obs_sceneitem_t *[]){a, b}, 2);

	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_UP);
	assert_list(scene, (obs_sceneitem_t *[]){b, a}, 2);
	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_DOWN);
	assert_list(scene, (obs_sceneitem_t *[]){a, b}, 2);
	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_TOP);
	assert_list(scene, (obs_sceneitem_t *[]){b, a}, 2);
	obs_sceneitem_set_order(a, OBS_ORDER_MOVE_BOTTOM);
	assert_list(scene, (obs_sceneitem_t *[]){a, b}, 2);

	obs_scene_release(scene);
	drain();
}

/* Every position of a four-item list, from each end. */
static void set_order_position_relinks(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-position");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-position-a");
	obs_sceneitem_t *b = add_input(scene, "item-link-position-b");
	obs_sceneitem_t *c = add_input(scene, "item-link-position-c");
	obs_sceneitem_t *d = add_input(scene, "item-link-position-d");

	obs_sceneitem_set_order_position(a, 2);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, a, d}, 4);

	obs_sceneitem_set_order_position(a, 3);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, d, a}, 4);

	obs_sceneitem_set_order_position(a, 0);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c, d}, 4);

	obs_sceneitem_set_order_position(d, 1);
	assert_list(scene, (obs_sceneitem_t *[]){a, d, b, c}, 4);

	obs_sceneitem_set_order_position(d, 0);
	assert_list(scene, (obs_sceneitem_t *[]){d, a, b, c}, 4);

	obs_sceneitem_set_order_position(b, 1);
	assert_list(scene, (obs_sceneitem_t *[]){d, b, a, c}, 4);

	obs_scene_release(scene);
	drain();
}

/* Into a group (its bottom, empty or not) and back out (the scene's bottom). */
static void group_add_remove_relinks(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-group");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-group-a");
	obs_sceneitem_t *b = add_input(scene, "item-link-group-b");
	obs_sceneitem_t *group = obs_scene_add_group(scene, "item-link-group-g");
	assert_non_null(group);
	obs_sceneitem_t *c = add_input(scene, "item-link-group-c");
	obs_scene_t *groupscene = obs_sceneitem_group_get_scene(group);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, group, c}, 4);
	assert_list(groupscene, NULL, 0);

	obs_sceneitem_group_add_item(group, b);
	assert_list(scene, (obs_sceneitem_t *[]){a, group, c}, 3);
	assert_list(groupscene, (obs_sceneitem_t *[]){b}, 1);

	obs_sceneitem_group_add_item(group, c);
	assert_list(scene, (obs_sceneitem_t *[]){a, group}, 2);
	assert_list(groupscene, (obs_sceneitem_t *[]){c, b}, 2);

	obs_sceneitem_group_add_item(group, a);
	assert_list(scene, (obs_sceneitem_t *[]){group}, 1);
	assert_list(groupscene, (obs_sceneitem_t *[]){a, c, b}, 3);

	obs_sceneitem_group_remove_item(group, c);
	assert_list(scene, (obs_sceneitem_t *[]){c, group}, 2);
	assert_list(groupscene, (obs_sceneitem_t *[]){a, b}, 2);

	obs_sceneitem_group_remove_item(group, b);
	assert_list(scene, (obs_sceneitem_t *[]){b, c, group}, 3);
	assert_list(groupscene, (obs_sceneitem_t *[]){a}, 1);

	obs_sceneitem_group_remove_item(group, a);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, c, group}, 4);
	assert_list(groupscene, NULL, 0);

	obs_scene_release(scene);
	drain();
}

/* The removed item keeps its old neighbours but has no parent. */
static void remove_relinks(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-remove");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-remove-a");
	obs_sceneitem_t *b = add_input(scene, "item-link-remove-b");
	obs_sceneitem_t *c = add_input(scene, "item-link-remove-c");
	obs_sceneitem_t *d = add_input(scene, "item-link-remove-d");
	obs_sceneitem_t *e = add_input(scene, "item-link-remove-e");

	obs_sceneitem_addref(c);
	obs_sceneitem_remove(c);
	assert_list(scene, (obs_sceneitem_t *[]){a, b, d, e}, 4);
	assert_null(c->parent);
	assert_ptr_equal(c->prev, b);
	assert_ptr_equal(c->next, d);
	obs_sceneitem_release(c);

	obs_sceneitem_addref(a);
	obs_sceneitem_remove(a);
	assert_list(scene, (obs_sceneitem_t *[]){b, d, e}, 3);
	assert_null(a->parent);
	assert_null(a->prev);
	assert_ptr_equal(a->next, b);
	obs_sceneitem_release(a);

	obs_sceneitem_addref(e);
	obs_sceneitem_remove(e);
	assert_list(scene, (obs_sceneitem_t *[]){b, d}, 2);
	assert_null(e->parent);
	assert_ptr_equal(e->prev, d);
	assert_null(e->next);
	obs_sceneitem_release(e);

	obs_sceneitem_remove(b);
	assert_list(scene, (obs_sceneitem_t *[]){d}, 1);
	obs_sceneitem_remove(d);
	assert_list(scene, NULL, 0);

	obs_scene_release(scene);
	drain();
}

/* Grouping a bottom, middle and top item, then ungrouping them again. */
static void insert_group_and_ungroup_relink(void **state)
{
	(void)state;
	obs_scene_t *scene = obs_scene_create("item-link-insert");
	assert_non_null(scene);
	obs_sceneitem_t *a = add_input(scene, "item-link-insert-a");
	obs_sceneitem_t *b = add_input(scene, "item-link-insert-b");
	obs_sceneitem_t *c = add_input(scene, "item-link-insert-c");
	obs_sceneitem_t *d = add_input(scene, "item-link-insert-d");
	obs_sceneitem_t *e = add_input(scene, "item-link-insert-e");

	obs_sceneitem_t *grouped[] = {a, c, e};
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "item-link-insert-g", grouped, 3);
	assert_non_null(group);
	obs_scene_t *groupscene = obs_sceneitem_group_get_scene(group);

	/* The items are out of the scene's list and the group took their place
	 * in it; the group's own list is rebuilt from them. */
	struct obs_scene_item *walk = scene->first_item;
	size_t count = 0;
	bool saw_group = false;
	while (walk) {
		assert_ptr_equal(walk->parent, scene);
		assert_true(walk != a && walk != c && walk != e);
		if (walk == group)
			saw_group = true;
		if (walk->next)
			assert_ptr_equal(walk->next->prev, walk);
		walk = walk->next;
		count++;
	}
	assert_true(saw_group);
	assert_int_equal(count, 3);
	assert_null(scene->first_item->prev);
	assert_ptr_equal(a->parent, groupscene);
	assert_ptr_equal(c->parent, groupscene);
	assert_ptr_equal(e->parent, groupscene);

	obs_sceneitem_group_ungroup(group);

	/* Ungroup duplicates the group's items into the scene and detaches the
	 * group item: the list is the two kept items and three new ones. */
	walk = scene->first_item;
	count = 0;
	bool saw_b = false, saw_d = false;
	while (walk) {
		assert_ptr_equal(walk->parent, scene);
		assert_true(walk != group);
		if (walk == b)
			saw_b = true;
		if (walk == d)
			saw_d = true;
		if (walk->next)
			assert_ptr_equal(walk->next->prev, walk);
		walk = walk->next;
		count++;
	}
	assert_true(saw_b);
	assert_true(saw_d);
	assert_int_equal(count, 5);
	assert_null(scene->first_item->prev);

	obs_scene_release(scene);
	drain();
}

static int setup(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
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
		cmocka_unit_test(set_order_relinks),
		cmocka_unit_test(set_order_small_lists),
		cmocka_unit_test(set_order_position_relinks),
		cmocka_unit_test(group_add_remove_relinks),
		cmocka_unit_test(remove_relinks),
		cmocka_unit_test(insert_group_and_ungroup_relink),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
