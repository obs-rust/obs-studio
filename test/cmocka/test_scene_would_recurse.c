/* Characterizes the recursion check (move_would_recurse() over
 * contains_source_cb(), #7231) that obs_sceneitem_group_add_item() and
 * obs_scene_reorder_items2() run before moving an item into a group, on
 * real scenes of a started libobs (no graphics). Moving an item into a
 * group's scene is refused when the item's source is that scene's source or
 * when the scene's source is anywhere in the item source's full tree:
 *
 *   - a scene two levels above the group (C holds A, A holds the group) is
 *     refused, and nothing moves;
 *   - a hidden item on the way (C's item of A hidden) still counts: the
 *     whole tree is walked, not only what shows;
 *   - a scene with its own nested scene that does not hold the group moves
 *     into it;
 *   - obs_scene_reorder_items2() refuses an order that puts the two-level
 *     container into the group and applies one that puts the unrelated
 *     nested scene there.
 *
 * test_sceneitem_group_add_remove and test_scene_reorder_items2 cover the
 * direct cases (the group itself, a scene that holds the group directly).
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

#define INPUT_ID "scene_would_recurse_input"
#define SKIP 77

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
	return "would recurse input";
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

static bool count_item(obs_scene_t *scene, obs_sceneitem_t *item, void *data)
{
	(void)scene;
	(void)item;
	(*(int *)data)++;
	return true;
}

static int item_count(obs_scene_t *scene)
{
	int count = 0;
	obs_scene_enum_items(scene, count_item, &count);
	return count;
}

/* Scene B holds c_in_b (scene C, which holds scene A, which holds group G),
 * g_in_b (group G again) and d_in_b (scene D, which holds scene E, which
 * holds an input). */
struct fixture {
	obs_scene_t *a, *b, *c, *d, *e;
	obs_source_t *input;
	obs_sceneitem_t *a_in_c;
	obs_sceneitem_t *c_in_b, *g_in_b, *d_in_b;
	obs_scene_t *group_scene;
};

static void name_of(char *out, size_t size, const char *tag, const char *what)
{
	snprintf(out, size, "%s-%s", tag, what);
}

/* Names start with `tag`, so every case has its own. */
static void make_fixture(struct fixture *f, bool hide_a_in_c, const char *tag)
{
	char name[64];
	memset(f, 0, sizeof(*f));
	name_of(name, sizeof(name), tag, "a");
	f->a = obs_scene_create(name);
	name_of(name, sizeof(name), tag, "b");
	f->b = obs_scene_create(name);
	name_of(name, sizeof(name), tag, "c");
	f->c = obs_scene_create(name);
	name_of(name, sizeof(name), tag, "d");
	f->d = obs_scene_create(name);
	name_of(name, sizeof(name), tag, "e");
	f->e = obs_scene_create(name);
	assert_non_null(f->a);
	assert_non_null(f->b);
	assert_non_null(f->c);
	assert_non_null(f->d);
	assert_non_null(f->e);

	name_of(name, sizeof(name), tag, "g");
	obs_sceneitem_t *g_in_a = obs_scene_add_group(f->a, name);
	assert_non_null(g_in_a);
	f->a_in_c = obs_scene_add(f->c, obs_scene_get_source(f->a));
	assert_non_null(f->a_in_c);
	if (hide_a_in_c)
		obs_sceneitem_set_visible(f->a_in_c, false);

	name_of(name, sizeof(name), tag, "input");
	f->input = obs_source_create_private(INPUT_ID, name, NULL);
	assert_non_null(f->input);
	assert_non_null(obs_scene_add(f->e, f->input));
	assert_non_null(obs_scene_add(f->d, obs_scene_get_source(f->e)));

	f->c_in_b = obs_scene_add(f->b, obs_scene_get_source(f->c));
	f->g_in_b = obs_scene_add(f->b, obs_sceneitem_get_source(g_in_a));
	f->d_in_b = obs_scene_add(f->b, obs_scene_get_source(f->d));
	assert_non_null(f->c_in_b);
	assert_non_null(f->g_in_b);
	assert_non_null(f->d_in_b);
	f->group_scene = obs_sceneitem_group_get_scene(f->g_in_b);
	assert_non_null(f->group_scene);
	assert_int_equal(item_count(f->group_scene), 0);
	assert_int_equal(item_count(f->b), 3);
}

static void free_fixture(struct fixture *f)
{
	obs_scene_release(f->b);
	obs_scene_release(f->c);
	obs_scene_release(f->a);
	obs_scene_release(f->d);
	obs_scene_release(f->e);
	obs_source_release(f->input);
	drain();
}

/* C holds A, which holds the group: C cannot go into the group. */
static void two_levels_up_refused(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, false, "up2");

	warnings = 0;
	obs_sceneitem_group_add_item(f.g_in_b, f.c_in_b);
	assert_int_equal(warnings, 1);
	assert_string_equal(last_warning, "Not adding 'up2-c' to group 'up2-g': it contains the group");
	assert_int_equal(item_count(f.group_scene), 0);
	assert_int_equal(item_count(f.b), 3);

	free_fixture(&f);
}

/* The same with C's item of A hidden: the whole tree is walked. */
static void hidden_link_still_counts(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, true, "hid");
	assert_false(obs_sceneitem_visible(f.a_in_c));

	warnings = 0;
	obs_sceneitem_group_add_item(f.g_in_b, f.c_in_b);
	assert_int_equal(warnings, 1);
	assert_string_equal(last_warning, "Not adding 'hid-c' to group 'hid-g': it contains the group");
	assert_int_equal(item_count(f.group_scene), 0);
	assert_int_equal(item_count(f.b), 3);

	free_fixture(&f);
}

/* D holds E, which holds an input but not the group: D moves in. */
static void unrelated_nested_scene_moves(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, false, "far");

	warnings = 0;
	obs_sceneitem_group_add_item(f.g_in_b, f.d_in_b);
	assert_int_equal(warnings, 0);
	assert_int_equal(item_count(f.group_scene), 1);
	assert_non_null(obs_scene_find_source(f.group_scene, "far-d"));
	assert_int_equal(item_count(f.b), 2);

	free_fixture(&f);
}

/* obs_scene_reorder_items2() runs the same check. */
static void reorder_uses_the_check(void **state)
{
	(void)state;
	struct fixture f;
	make_fixture(&f, true, "ord");

	struct obs_sceneitem_order_info c_into_group[] = {{NULL, f.g_in_b}, {f.g_in_b, f.c_in_b}, {NULL, f.d_in_b}};
	warnings = 0;
	assert_false(obs_scene_reorder_items2(f.b, c_into_group, 3));
	assert_int_equal(warnings, 1);
	assert_string_equal(last_warning, "Not reordering: 'ord-c' cannot go into group 'ord-g', which it contains");
	assert_int_equal(item_count(f.group_scene), 0);
	assert_int_equal(item_count(f.b), 3);

	struct obs_sceneitem_order_info d_into_group[] = {{NULL, f.c_in_b}, {NULL, f.g_in_b}, {f.g_in_b, f.d_in_b}};
	warnings = 0;
	assert_true(obs_scene_reorder_items2(f.b, d_into_group, 3));
	assert_int_equal(warnings, 0);
	assert_int_equal(item_count(f.group_scene), 1);
	assert_int_equal(item_count(f.b), 2);

	free_fixture(&f);
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(count_warnings, NULL);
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
		cmocka_unit_test(two_levels_up_refused),
		cmocka_unit_test(hidden_link_still_counts),
		cmocka_unit_test(unrelated_nested_scene_moves),
		cmocka_unit_test(reorder_uses_the_check),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
