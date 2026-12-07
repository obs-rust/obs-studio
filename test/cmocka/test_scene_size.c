/* Characterizes scene_getwidth() and scene_getheight(), the get_width and
 * get_height callbacks of the scene and the group source types (#6289), on
 * real scenes of a started libobs (no graphics, so the main canvas has no mix
 * unless a case lends it one). Reached through obs_source_get_width() and
 * obs_source_get_height(), as every caller does:
 *
 *   - a scene with a custom size (scene_load() of "custom_size", "cx" and
 *     "cy") answers the stored size, whatever its canvas, the main mix or a
 *     stored 0;
 *   - a group always has a custom size: an empty group answers 0x0, even on
 *     a sized canvas, and a group of items answers the size its items span;
 *   - otherwise a scene on a canvas answers that canvas's base size, read
 *     through the scene's weak canvas reference at the call, so it follows a
 *     change of the canvas's base size; a scene on its own canvas answers
 *     that canvas's size, not the main one;
 *   - a weak canvas reference whose canvas is gone answers 0x0, without
 *     falling back to the main mix;
 *   - a scene with no canvas answers the main canvas mix's base size, and
 *     0x0 while the main canvas has no mix (#2253).
 *
 * obs_startup() needs a display on Linux, so the cases skip without one (run
 * under xvfb-run). */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdio.h>
#include <cmocka.h>
#include "libobs/build/libobs.pch.h"

#define INPUT_ID "scene_size_input"
#define INPUT_CX 40
#define INPUT_CY 30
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
	return "scene size input";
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
	return INPUT_CX;
}

static uint32_t input_height(void *data)
{
	(void)data;
	return INPUT_CY;
}

static void drain(void)
{
	while (obs_wait_for_destroy_queue())
		;
}

static void assert_size(obs_scene_t *scene, uint32_t cx, uint32_t cy)
{
	obs_source_t *source = obs_scene_get_source(scene);
	assert_int_equal(obs_source_get_width(source), cx);
	assert_int_equal(obs_source_get_height(source), cy);
}

/* The main canvas's base size, set for the case and put back after. */
struct main_size {
	obs_canvas_t *canvas;
	uint32_t cx;
	uint32_t cy;
};

static void set_main_size(struct main_size *saved, uint32_t cx, uint32_t cy)
{
	saved->canvas = obs_get_main_canvas();
	assert_non_null(saved->canvas);
	saved->cx = saved->canvas->ovi.base_width;
	saved->cy = saved->canvas->ovi.base_height;
	saved->canvas->ovi.base_width = cx;
	saved->canvas->ovi.base_height = cy;
}

static void restore_main_size(struct main_size *saved)
{
	saved->canvas->ovi.base_width = saved->cx;
	saved->canvas->ovi.base_height = saved->cy;
	obs_canvas_release(saved->canvas);
}

/* Loads a custom size into the scene as scene_load() does from a saved
 * scene collection. */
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

static void scene_answers_its_canvas_size(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_scene_t *scene = obs_scene_create("size main");
	assert_non_null(scene);
	assert_non_null(obs_scene_get_source(scene)->canvas);
	assert_size(scene, 1280, 720);

	/* Read at the call: a new base size is seen at once. */
	saved.canvas->ovi.base_width = 1920;
	saved.canvas->ovi.base_height = 1080;
	assert_size(scene, 1920, 1080);

	obs_scene_release(scene);
	restore_main_size(&saved);
	drain();
}

static void scene_answers_its_own_canvas_not_main(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_canvas_t *canvas = obs_canvas_create_private("size own", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;

	obs_scene_t *scene = obs_canvas_scene_create(canvas, "size own scene");
	assert_non_null(scene);
	assert_size(scene, 640, 360);

	canvas->ovi.base_width = 300;
	canvas->ovi.base_height = 200;
	assert_size(scene, 300, 200);

	/* A canvas with no base size answers 0x0, not the main size. */
	canvas->ovi.base_width = 0;
	canvas->ovi.base_height = 0;
	assert_size(scene, 0, 0);

	obs_scene_release(scene);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	restore_main_size(&saved);
	drain();
}

static void custom_size_wins(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_scene_t *scene = obs_scene_create("size custom");
	assert_non_null(scene);
	assert_size(scene, 1280, 720);

	load_custom_size(scene, 500, 400);
	assert_size(scene, 500, 400);

	/* The canvas no longer matters. */
	saved.canvas->ovi.base_width = 1920;
	saved.canvas->ovi.base_height = 1080;
	assert_size(scene, 500, 400);

	/* A stored 0 is answered as such, not replaced by the canvas's. */
	load_custom_size(scene, 0, 0);
	assert_size(scene, 0, 0);

	/* Width and height are read on their own. */
	load_custom_size(scene, 7, 0);
	assert_size(scene, 7, 0);

	/* A load without custom_size keeps the custom size. */
	obs_source_t *source = obs_scene_get_source(scene);
	obs_data_t *settings = obs_data_create();
	source->info.load(source->context.data, settings);
	obs_data_release(settings);
	assert_size(scene, 7, 0);

	obs_scene_release(scene);
	restore_main_size(&saved);
	drain();
}

static void group_answers_its_stored_size(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_scene_t *scene = obs_scene_create("size group parent");
	assert_non_null(scene);

	obs_sceneitem_t *empty = obs_scene_add_group(scene, "size empty group");
	assert_non_null(empty);
	obs_scene_t *empty_group = obs_sceneitem_group_get_scene(empty);
	assert_non_null(obs_scene_get_source(empty_group)->canvas);
	assert_size(empty_group, 0, 0);

	obs_source_t *input = obs_source_create_private(INPUT_ID, "size group input", NULL);
	assert_non_null(input);
	obs_sceneitem_t *item = obs_scene_add(scene, input);
	assert_non_null(item);
	struct vec2 pos = {10.0f, 20.0f};
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_t *group = obs_scene_insert_group(scene, "size group", &item, 1);
	assert_non_null(group);
	assert_size(obs_sceneitem_group_get_scene(group), INPUT_CX, INPUT_CY);

	/* The canvas does not change a group's size. */
	saved.canvas->ovi.base_width = 1920;
	saved.canvas->ovi.base_height = 1080;
	assert_size(obs_sceneitem_group_get_scene(group), INPUT_CX, INPUT_CY);
	assert_size(empty_group, 0, 0);

	obs_scene_release(scene);
	obs_source_release(input);
	restore_main_size(&saved);
	drain();
}

static void gone_canvas_answers_zero(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_scene_t *scene = obs_scene_create("size gone");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);

	obs_canvas_t *canvas = obs_canvas_create_private("size gone canvas", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	drain();
	obs_canvas_t *dead = obs_weak_canvas_get_canvas(weak);
	assert_null(dead);

	/* A main mix is there, but the canvas branch answers on its own. */
	struct obs_core_video_mix mix = {0};
	mix.ovi.base_width = 800;
	mix.ovi.base_height = 600;
	struct obs_core_video_mix *main_mix = saved.canvas->mix;
	saved.canvas->mix = &mix;

	obs_weak_canvas_t *own = source->canvas;
	source->canvas = weak;
	assert_size(scene, 0, 0);
	source->canvas = own;
	assert_size(scene, 1280, 720);

	saved.canvas->mix = main_mix;
	obs_weak_canvas_release(weak);
	obs_scene_release(scene);
	restore_main_size(&saved);
	drain();
}

static void no_canvas_answers_main_mix(void **state)
{
	(void)state;
	struct main_size saved;
	set_main_size(&saved, 1280, 720);

	obs_scene_t *scene = obs_scene_create("size no canvas");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	obs_weak_canvas_t *own = source->canvas;
	assert_non_null(own);
	source->canvas = NULL;

	/* No video yet: the main canvas has no mix (#2253). */
	assert_null(saved.canvas->mix);
	assert_size(scene, 0, 0);

	struct obs_core_video_mix mix = {0};
	mix.ovi.base_width = 800;
	mix.ovi.base_height = 600;
	saved.canvas->mix = &mix;
	assert_size(scene, 800, 600);

	/* The mix's base size, not the canvas's. */
	mix.ovi.base_width = 1024;
	mix.ovi.base_height = 768;
	assert_size(scene, 1024, 768);

	/* A custom size still wins. */
	load_custom_size(scene, 50, 60);
	assert_size(scene, 50, 60);

	saved.canvas->mix = NULL;
	source->canvas = own;
	obs_scene_release(scene);
	restore_main_size(&saved);
	drain();
}

static int setup(void **state)
{
	(void)state;
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL))
		exit(SKIP);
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
		cmocka_unit_test(scene_answers_its_canvas_size),
		cmocka_unit_test(scene_answers_its_own_canvas_not_main),
		cmocka_unit_test(custom_size_wins),
		cmocka_unit_test(group_answers_its_stored_size),
		cmocka_unit_test(gone_canvas_answers_zero),
		cmocka_unit_test(no_canvas_answers_main_mix),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
