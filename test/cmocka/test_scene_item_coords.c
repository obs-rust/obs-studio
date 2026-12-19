/* Characterizes the scene item coordinate wrappers of
 * libobs/obs-scenes-item-coords.c.h (#7344) on real scenes of a started
 * libobs (no graphics). Each one reads the canvas size the item's relative
 * coordinates are measured against and converts with obs-scene-coords.c.h;
 * what this test pins is the choice each makes for the item:
 *
 *   - pos_to_absolute() and size_to_absolute() (obs_sceneitem_get_pos(),
 *     obs_sceneitem_get_bounds(), obs_sceneitem_get_info2()) nudge the answer
 *     to a half pixel for a plain item of a scene, a nested scene's item and
 *     an item with no parent, and not for a group item or an item inside a
 *     group;
 *   - pos_from_absolute() and size_from_absolute() (obs_sceneitem_set_info2(),
 *     obs_sceneitem_set_bounds()) never nudge, and the size reads only the
 *     canvas height;
 *   - item_canvas_scale() and item_relative_scale() (obs_sceneitem_get_scale(),
 *     obs_sceneitem_get_info2(), obs_sceneitem_set_info2()) rescale against
 *     the item's scale_ref height for a plain item and an item inside a group,
 *     and keep the scale as it is for a group item and a nested scene's item.
 *
 * The main canvas is 8x6, so a relative 0.25 is 4.75 x 3.75 before the nudge
 * and 5 x 4 after it; every value is exact in float, so no contraction can
 * change it. obs_startup() needs a display on Linux, so the cases skip
 * without one (run under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_item_coords_input"
#define SKIP 77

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
	return "scene item coords input";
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

static uint32_t input_width(void *data)
{
	(void)data;
	return 40;
}

static uint32_t input_height(void *data)
{
	(void)data;
	return 30;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static void expect_vec2(const struct vec2 *got, float x, float y, const char *what)
{
	if (got->x == x && got->y == y)
		return;
	fprintf(stderr, "%s: (%g, %g), expected (%g, %g)\n", what, got->x, got->y, x, y);
	fail();
}

/* The main canvas's base size and mix as setup() found them, put back after
 * each case. */
static uint32_t pristine_cx;
static uint32_t pristine_cy;
static struct obs_core_video_mix *pristine_mix;

/* The mix a case lends the main canvas; static, so it never dangles. */
static struct obs_core_video_mix lent_mix;

static obs_canvas_t *set_main_size(uint32_t cx, uint32_t cy)
{
	obs_canvas_t *canvas = obs_get_main_canvas();
	assert_non_null(canvas);
	canvas->mix = pristine_mix;
	canvas->ovi.base_width = cx;
	canvas->ovi.base_height = cy;
	return canvas;
}

static void restore_main(obs_canvas_t *canvas)
{
	canvas->mix = pristine_mix;
	canvas->ovi.base_width = pristine_cx;
	canvas->ovi.base_height = pristine_cy;
	obs_canvas_release(canvas);
}

/* Puts the relative 0.25 on the item's position and bounds, then reads them
 * back absolute through the single getters and obs_sceneitem_get_info2(). */
static void expect_to_absolute(obs_sceneitem_t *item, float pos_x, float pos_y, float bounds, const char *what)
{
	vec2_set(&item->pos, 0.25f, 0.25f);
	vec2_set(&item->bounds, 0.25f, 0.25f);

	struct vec2 got;
	obs_sceneitem_get_pos(item, &got);
	expect_vec2(&got, pos_x, pos_y, what);
	obs_sceneitem_get_bounds(item, &got);
	expect_vec2(&got, bounds, bounds, what);

	struct obs_transform_info info;
	obs_sceneitem_get_info2(item, &info);
	expect_vec2(&info.pos, pos_x, pos_y, what);
	expect_vec2(&info.bounds, bounds, bounds, what);
}

/* With the item's scale (3, 3) on a canvas twice its scale_ref height, reads
 * the scale back, then sets (4, 4) through obs_sceneitem_set_info2() at the
 * position (10, 9) and bounds (3, 6), and checks what it stored. */
static void expect_scale_and_from_absolute(obs_canvas_t *canvas, obs_sceneitem_t *item, bool keep_scale,
					   const char *what)
{
	vec2_set(&item->scale_ref, 8.0f, 6.0f);
	vec2_set(&item->scale, 3.0f, 3.0f);
	canvas->ovi.base_height = 12;

	struct vec2 got;
	obs_sceneitem_get_scale(item, &got);
	expect_vec2(&got, keep_scale ? 3.0f : 6.0f, keep_scale ? 3.0f : 6.0f, what);
	struct obs_transform_info info;
	obs_sceneitem_get_info2(item, &info);
	expect_vec2(&info.scale, keep_scale ? 3.0f : 6.0f, keep_scale ? 3.0f : 6.0f, what);

	info.pos.x = 10.0f;
	info.pos.y = 9.0f;
	vec2_set(&info.scale, 4.0f, 4.0f);
	vec2_set(&info.bounds, 3.0f, 6.0f);
	info.bounds_type = OBS_BOUNDS_NONE;
	obs_sceneitem_set_info2(item, &info);
	/* (2 * 10 - 8) / 12 and 2 * 9 / 12 - 1, not nudged; 2 * 3 / 12 and
	 * 2 * 6 / 12; the scale times 6 / 12 unless it is kept. */
	expect_vec2(&item->pos, 1.0f, 0.5f, what);
	expect_vec2(&item->bounds, 0.5f, 1.0f, what);
	expect_vec2(&item->scale, keep_scale ? 4.0f : 2.0f, keep_scale ? 4.0f : 2.0f, what);

	/* The size reads only the height. */
	canvas->ovi.base_width = 1000;
	struct vec2 bounds = {6.0f, 3.0f};
	obs_sceneitem_set_bounds(item, &bounds);
	expect_vec2(&item->bounds, 1.0f, 0.5f, what);

	canvas->ovi.base_width = 8;
	canvas->ovi.base_height = 6;
}

static void scene_item_nudges_and_rescales(void **state)
{
	(void)state;
	obs_canvas_t *canvas = set_main_size(8, 6);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "coords plain input", NULL);
	assert_non_null(input);
	obs_scene_t *scene = obs_scene_create("coords plain");
	assert_non_null(scene);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	assert_false(item->absolute_coordinates);
	assert_false(item->is_group);
	assert_false(item->is_scene);

	expect_to_absolute(item, 5.0f, 4.0f, 1.0f, "plain item, nudged");
	expect_scale_and_from_absolute(canvas, item, false, "plain item");

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(canvas);
	drain();
}

static void group_item_keeps_scale_without_nudge(void **state)
{
	(void)state;
	obs_canvas_t *canvas = set_main_size(8, 6);
	obs_scene_t *scene = obs_scene_create("coords group parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "coords group");
	assert_non_null(group_item);
	assert_true(group_item->is_group);
	assert_false(group_item->is_scene);

	expect_to_absolute(group_item, 4.75f, 3.75f, 0.75f, "group item, not nudged");
	expect_scale_and_from_absolute(canvas, group_item, true, "group item");

	obs_scene_release(scene);
	restore_main(canvas);
	drain();
}

static void group_child_rescales_without_nudge(void **state)
{
	(void)state;
	obs_canvas_t *canvas = set_main_size(8, 6);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "coords child input", NULL);
	assert_non_null(input);
	obs_scene_t *scene = obs_scene_create("coords child parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "coords child group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	assert_non_null(group);
	/* The group's canvas is the main canvas: the child reads 8x6. */
	assert_non_null(obs_scene_get_source(group)->canvas);
	obs_sceneitem_t *child = obs_scene_add(group, input);
	assert_non_null(child);
	assert_false(child->is_group);
	assert_true(child->parent->is_group);

	expect_to_absolute(child, 4.75f, 3.75f, 0.75f, "group child, not nudged");
	expect_scale_and_from_absolute(canvas, child, false, "group child");

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(canvas);
	drain();
}

static void nested_scene_keeps_scale_and_nudges(void **state)
{
	(void)state;
	obs_canvas_t *canvas = set_main_size(8, 6);
	obs_scene_t *inner = obs_scene_create("coords nested inner");
	assert_non_null(inner);
	obs_scene_t *scene = obs_scene_create("coords nested outer");
	assert_non_null(scene);
	obs_sceneitem_t *item = obs_scene_add(scene, obs_scene_get_source(inner));
	assert_non_null(item);
	assert_false(item->is_group);
	assert_true(item->is_scene);

	expect_to_absolute(item, 5.0f, 4.0f, 1.0f, "nested scene, nudged");
	expect_scale_and_from_absolute(canvas, item, true, "nested scene");

	obs_scene_release(scene);
	obs_scene_release(inner);
	restore_main(canvas);
	drain();
}

static void removed_item_nudges_on_the_main_mix(void **state)
{
	(void)state;
	obs_canvas_t *canvas = set_main_size(1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "coords removed input", NULL);
	assert_non_null(input);
	obs_scene_t *scene = obs_scene_create("coords removed");
	assert_non_null(scene);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	obs_sceneitem_addref(item);
	obs_sceneitem_remove(item);
	assert_null(item->parent);

	/* No parent: the main mix's 8x6, and no group parent to stop the
	 * nudge. */
	memset(&lent_mix, 0, sizeof(lent_mix));
	lent_mix.ovi.base_width = 8;
	lent_mix.ovi.base_height = 6;
	canvas->mix = &lent_mix;
	expect_to_absolute(item, 5.0f, 4.0f, 1.0f, "removed item, nudged");
	canvas->mix = pristine_mix;

	obs_sceneitem_release(item);
	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(canvas);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
	obs_canvas_t *main_canvas = obs_get_main_canvas();
	if (!main_canvas)
		exit(SKIP);
	pristine_cx = main_canvas->ovi.base_width;
	pristine_cy = main_canvas->ovi.base_height;
	pristine_mix = main_canvas->mix;
	obs_canvas_release(main_canvas);
	struct obs_source_info input = {
		.id = INPUT_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = input_name,
		.create = input_create,
		.destroy = input_destroy,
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
		cmocka_unit_test(scene_item_nudges_and_rescales),
		cmocka_unit_test(group_item_keeps_scale_without_nudge),
		cmocka_unit_test(group_child_rescales_without_nudge),
		cmocka_unit_test(nested_scene_keeps_scale_and_nudges),
		cmocka_unit_test(removed_item_nudges_on_the_main_mix),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
