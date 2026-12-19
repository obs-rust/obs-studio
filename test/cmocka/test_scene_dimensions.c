/* Characterizes get_scene_dimensions() (libobs/obs-scenes-scene-dimensions.c.h,
 * #7264), the canvas size a scene item's relative coordinates are measured
 * against, on real scenes of a started libobs (no graphics, so the main canvas
 * has no mix unless a case lends it one). Observed through the scale_ref a new
 * item gets from it (obs_scene_add()) and through obs_sceneitem_get_pos() and
 * obs_sceneitem_get_scale(), which convert with it:
 *
 *   - an item of a scene reads that scene's size: the main canvas's base size
 *     for a scene on the main canvas (not the main mix's), its stored size for
 *     a scene with a custom size, and its own canvas's base size for a scene
 *     on a private canvas, each read at the call;
 *   - an item of a group that has a canvas reads that canvas's base size
 *     through the group's weak reference, not the group's own size and not
 *     the main mix's, and 0x0 when that canvas is gone (no fallback);
 *   - an item of a group with no canvas, and an item with no parent (removed
 *     from its scene, still referenced), read the main canvas mix's base
 *     size, and 0x0 while the main canvas has no mix (#2253).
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

#define INPUT_ID "scene_dimensions_input"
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
	return "scene dimensions input";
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

/* The main canvas's base size and mix as setup() found them. Each case
 * starts from them, so a case that failed half way does not leave its size
 * or lent mix behind for the next one. */
static uint32_t pristine_cx;
static uint32_t pristine_cy;
static struct obs_core_video_mix *pristine_mix;

/* The mix a case lends the main canvas; static, so it never dangles. */
static struct obs_core_video_mix lent_mix;

/* The main canvas, with its base size set for the case and put back after. */
struct main_state {
	obs_canvas_t *canvas;
};

static void set_main_size(struct main_state *saved, uint32_t cx, uint32_t cy)
{
	saved->canvas = obs_get_main_canvas();
	assert_non_null(saved->canvas);
	saved->canvas->mix = pristine_mix;
	saved->canvas->ovi.base_width = cx;
	saved->canvas->ovi.base_height = cy;
}

static void restore_main(struct main_state *saved)
{
	saved->canvas->mix = pristine_mix;
	saved->canvas->ovi.base_width = pristine_cx;
	saved->canvas->ovi.base_height = pristine_cy;
	obs_canvas_release(saved->canvas);
}

/* Lends the main canvas a mix with this base size. */
static struct obs_core_video_mix *lend_mix(struct main_state *saved, uint32_t cx, uint32_t cy)
{
	memset(&lent_mix, 0, sizeof(lent_mix));
	lent_mix.ovi.base_width = cx;
	lent_mix.ovi.base_height = cy;
	saved->canvas->mix = &lent_mix;
	return &lent_mix;
}

/* Loads a custom size into the scene as scene_load() does from a saved scene
 * collection. */
static void load_custom_size(obs_scene_t *scene, uint32_t cx, uint32_t cy)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, "custom_size", true);
	obs_data_set_int(settings, "cx", cx);
	obs_data_set_int(settings, "cy", cy);
	source->info.load(source->context.data, settings);
	obs_data_release(settings);
}

/* A new item of `scene` and the scale_ref it got. */
static obs_sceneitem_t *add_input(obs_scene_t *scene, obs_source_t *input, float ref_x, float ref_y, const char *what)
{
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	assert_true(!item->absolute_coordinates);
	expect_vec2(&item->scale_ref, ref_x, ref_y, what);
	return item;
}

/* The item's absolute position for a relative (0, 0): half the dimensions. */
static void expect_centre(obs_sceneitem_t *item, float x, float y, const char *what)
{
	vec2_zero(&item->pos);
	struct vec2 pos;
	obs_sceneitem_get_pos(item, &pos);
	expect_vec2(&pos, x / 2.0f, y / 2.0f, what);
}

static void scene_item_reads_main_canvas_size(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions main input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions main");
	assert_non_null(scene);
	obs_sceneitem_t *item = add_input(scene, input, 1280.0f, 720.0f, "scale_ref on the main canvas");

	/* obs_sceneitem_set_pos() stores it relative to 1280x720. */
	struct vec2 pos = {640.0f, 360.0f};
	obs_sceneitem_set_pos(item, &pos);
	expect_vec2(&item->pos, 0.0f, 0.0f, "relative centre");

	/* Read at the call: a new base size is seen at once. */
	saved.canvas->ovi.base_width = 1920;
	saved.canvas->ovi.base_height = 1080;
	obs_sceneitem_get_pos(item, &pos);
	expect_vec2(&pos, 960.0f, 540.0f, "centre on 1920x1080");
	struct vec2 scale;
	obs_sceneitem_get_scale(item, &scale);
	expect_vec2(&scale, 1.5f, 1.5f, "scale on 1920x1080");

	/* A main mix does not matter to a scene on the main canvas. */
	lend_mix(&saved, 800, 600);
	obs_sceneitem_get_pos(item, &pos);
	expect_vec2(&pos, 960.0f, 540.0f, "centre with a main mix");
	obs_sceneitem_t *second = add_input(scene, input, 1920.0f, 1080.0f, "scale_ref with a main mix");
	(void)second;
	saved.canvas->mix = pristine_mix;

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void scene_item_reads_custom_size(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions custom input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions custom");
	assert_non_null(scene);
	load_custom_size(scene, 500, 400);
	obs_sceneitem_t *item = add_input(scene, input, 500.0f, 400.0f, "scale_ref of a custom size");
	expect_centre(item, 500.0f, 400.0f, "centre of a custom size");

	/* Width and height are read on their own. A load empties the scene
	 * first, so a new item reads the new size. */
	load_custom_size(scene, 300, 0);
	item = add_input(scene, input, 300.0f, 0.0f, "scale_ref of 300x0");
	expect_centre(item, 300.0f, 0.0f, "centre of 300x0");

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void scene_item_reads_own_canvas(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions own input", NULL);
	assert_non_null(input);

	obs_canvas_t *canvas = obs_canvas_create_private("dimensions own", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;

	obs_scene_t *scene = obs_canvas_scene_create(canvas, "dimensions own scene");
	assert_non_null(scene);
	obs_sceneitem_t *item = add_input(scene, input, 640.0f, 360.0f, "scale_ref on its own canvas");

	canvas->ovi.base_width = 300;
	canvas->ovi.base_height = 200;
	expect_centre(item, 300.0f, 200.0f, "centre on its own canvas");

	obs_scene_release(scene);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void group_item_reads_group_canvas(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions group input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions group parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "dimensions group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	assert_non_null(group);
	assert_non_null(obs_scene_get_source(group)->canvas);

	/* The group's canvas, not the group's own (empty, 0x0) size, and not
	 * the main mix's. */
	lend_mix(&saved, 800, 600);
	obs_sceneitem_t *item = add_input(group, input, 1280.0f, 720.0f, "scale_ref in a group");
	expect_centre(item, 1280.0f, 720.0f, "centre in a group");

	saved.canvas->ovi.base_width = 1000;
	saved.canvas->ovi.base_height = 500;
	expect_centre(item, 1000.0f, 500.0f, "centre in a group on 1000x500");
	struct vec2 scale;
	obs_sceneitem_get_scale(item, &scale);
	expect_vec2(&scale, 500.0f / 720.0f, 500.0f / 720.0f, "scale in a group on 1000x500");
	saved.canvas->mix = pristine_mix;

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void group_item_reads_zero_when_canvas_gone(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions gone input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions gone parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "dimensions gone group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	obs_source_t *group_source = obs_scene_get_source(group);
	obs_sceneitem_t *item = add_input(group, input, 1280.0f, 720.0f, "scale_ref in a group");

	obs_canvas_t *canvas = obs_canvas_create_private("dimensions gone canvas", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);

	/* The group's canvas, read through the weak reference at the call. */
	obs_weak_canvas_t *own = group_source->canvas;
	group_source->canvas = weak;
	expect_centre(item, 640.0f, 360.0f, "centre on another canvas");

	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	drain();
	obs_canvas_t *dead = obs_weak_canvas_get_canvas(weak);
	assert_null(dead);

	/* A main mix is there, but the canvas branch answers on its own. */
	lend_mix(&saved, 800, 600);
	expect_centre(item, 0.0f, 0.0f, "centre on a gone canvas");
	obs_sceneitem_t *second = add_input(group, input, 0.0f, 0.0f, "scale_ref on a gone canvas");
	(void)second;
	saved.canvas->mix = pristine_mix;

	group_source->canvas = own;
	obs_weak_canvas_release(weak);
	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void group_item_without_canvas_reads_main_mix(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions no canvas input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions no canvas parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "dimensions no canvas group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	obs_source_t *group_source = obs_scene_get_source(group);
	obs_weak_canvas_t *own = group_source->canvas;
	assert_non_null(own);
	group_source->canvas = NULL;

	/* No video yet: the main canvas has no mix (#2253). */
	assert_null(saved.canvas->mix);
	obs_sceneitem_t *item = add_input(group, input, 0.0f, 0.0f, "scale_ref with no main mix");
	expect_centre(item, 0.0f, 0.0f, "centre with no main mix");

	/* The mix's base size, not the main canvas's. */
	struct obs_core_video_mix *mix = lend_mix(&saved, 800, 600);
	expect_centre(item, 800.0f, 600.0f, "centre on the main mix");
	obs_sceneitem_t *second = add_input(group, input, 800.0f, 600.0f, "scale_ref on the main mix");
	(void)second;

	mix->ovi.base_width = 1024;
	mix->ovi.base_height = 0;
	expect_centre(item, 1024.0f, 0.0f, "centre on a 1024x0 mix");

	saved.canvas->mix = pristine_mix;
	group_source->canvas = own;
	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
	drain();
}

static void item_without_parent_reads_main_mix(void **state)
{
	(void)state;
	struct main_state saved;
	set_main_size(&saved, 1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "dimensions removed input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("dimensions removed");
	assert_non_null(scene);
	obs_sceneitem_t *item = add_input(scene, input, 1280.0f, 720.0f, "scale_ref before the remove");
	obs_sceneitem_addref(item);
	obs_sceneitem_remove(item);
	assert_null(item->parent);

	/* No main mix: 0x0. */
	assert_null(saved.canvas->mix);
	expect_centre(item, 0.0f, 0.0f, "centre with no parent and no mix");

	lend_mix(&saved, 800, 600);
	expect_centre(item, 800.0f, 600.0f, "centre with no parent on the main mix");
	struct vec2 scale;
	obs_sceneitem_get_scale(item, &scale);
	expect_vec2(&scale, 600.0f / 720.0f, 600.0f / 720.0f, "scale with no parent on the main mix");
	saved.canvas->mix = pristine_mix;

	obs_sceneitem_release(item);
	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(&saved);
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
		cmocka_unit_test(scene_item_reads_main_canvas_size),
		cmocka_unit_test(scene_item_reads_custom_size),
		cmocka_unit_test(scene_item_reads_own_canvas),
		cmocka_unit_test(group_item_reads_group_canvas),
		cmocka_unit_test(group_item_reads_zero_when_canvas_gone),
		cmocka_unit_test(group_item_without_canvas_reads_main_mix),
		cmocka_unit_test(item_without_parent_reads_main_mix),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
