/* Characterizes canvas_getwidth() and canvas_getheight()
 * (libobs/obs-scenes-canvas-size.c.h, #7348), the base size of the canvas
 * behind a scene source's weak canvas reference, on real scenes and canvases
 * of a started libobs (no graphics, so the main canvas has no mix unless a
 * case lends it one). Reached through obs_source_get_width() and
 * obs_source_get_height() of a scene with no custom size (scene_getwidth()
 * and scene_getheight()) and through a group child's position
 * (get_scene_dimensions()):
 *
 *   - each answers the canvas's base width or height, read at the call, each
 *     axis on its own (a 0 width does not zero the height);
 *   - a scene on its own canvas reads that canvas, a scene on the main canvas
 *     the main canvas, never the main mix;
 *   - a reference whose canvas is gone answers 0 on both axes, with a main
 *     mix there and with the scene's source still alive;
 *   - each read takes a strong reference only for the read: the canvas's
 *     strong count is back where it was after any number of reads, and the
 *     canvas still dies on its last release.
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

#define INPUT_ID "scene_canvas_size_input"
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
	return "scene canvas size input";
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

/* The main canvas's base size and mix as setup() found them, put back after
 * each case. */
static uint32_t pristine_cx;
static uint32_t pristine_cy;
static struct obs_core_video_mix *pristine_mix;

/* The mix a case lends the main canvas; static, so it never dangles. */
static struct obs_core_video_mix lent_mix;

static obs_canvas_t *main_canvas_sized(uint32_t cx, uint32_t cy)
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

static void lend_mix(obs_canvas_t *main_canvas, uint32_t cx, uint32_t cy)
{
	memset(&lent_mix, 0, sizeof(lent_mix));
	lent_mix.ovi.base_width = cx;
	lent_mix.ovi.base_height = cy;
	main_canvas->mix = &lent_mix;
}

/* The canvas's strong count, as obs_weak_canvas_get_canvas() and
 * obs_canvas_release() move it. */
static long strong_refs(const obs_canvas_t *canvas)
{
	const struct obs_weak_ref *control = (const struct obs_weak_ref *)canvas->context.control;
	return os_atomic_load_long(&control->refs);
}

static void expect_size(obs_source_t *source, uint32_t cx, uint32_t cy, const char *what)
{
	uint32_t got_cx = obs_source_get_width(source);
	uint32_t got_cy = obs_source_get_height(source);
	if (got_cx == cx && got_cy == cy)
		return;
	fprintf(stderr, "%s: %ux%u, expected %ux%u\n", what, got_cx, got_cy, cx, cy);
	fail();
}

static void own_canvas_size_is_read_at_each_call(void **state)
{
	(void)state;
	obs_canvas_t *main_canvas = main_canvas_sized(1280, 720);
	lend_mix(main_canvas, 800, 600);

	obs_canvas_t *canvas = obs_canvas_create_private("canvas size own", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "canvas size own scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);

	/* Its own canvas, not the main canvas or the main mix. */
	expect_size(source, 640, 360, "own canvas");

	/* Read at the call. */
	canvas->ovi.base_width = 1920;
	canvas->ovi.base_height = 1080;
	expect_size(source, 1920, 1080, "own canvas resized");

	/* Each axis on its own. */
	canvas->ovi.base_width = 0;
	canvas->ovi.base_height = 480;
	expect_size(source, 0, 480, "0 width");
	canvas->ovi.base_width = 720;
	canvas->ovi.base_height = 0;
	expect_size(source, 720, 0, "0 height");

	obs_scene_release(scene);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	restore_main(main_canvas);
	drain();
}

static void main_canvas_scene_reads_main_canvas(void **state)
{
	(void)state;
	obs_canvas_t *main_canvas = main_canvas_sized(1280, 720);
	lend_mix(main_canvas, 800, 600);

	obs_scene_t *scene = obs_scene_create("canvas size main scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);
	assert_non_null(source->canvas);

	expect_size(source, 1280, 720, "main canvas");
	main_canvas->ovi.base_width = 2560;
	main_canvas->ovi.base_height = 1440;
	expect_size(source, 2560, 1440, "main canvas resized");

	obs_scene_release(scene);
	restore_main(main_canvas);
	drain();
}

static void reads_release_their_reference(void **state)
{
	(void)state;
	obs_canvas_t *main_canvas = main_canvas_sized(1280, 720);

	obs_canvas_t *canvas = obs_canvas_create_private("canvas size refs", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 320;
	canvas->ovi.base_height = 240;
	obs_scene_t *scene = obs_canvas_scene_create(canvas, "canvas size refs scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);

	long before = strong_refs(canvas);
	for (int i = 0; i < 16; i++)
		expect_size(source, 320, 240, "repeated read");
	assert_int_equal(strong_refs(canvas), before);

	/* The reads left nothing behind: the canvas dies on its last release,
	 * with the scene's source still holding its weak reference. */
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	drain();
	obs_canvas_t *dead = obs_weak_canvas_get_canvas(weak);
	assert_null(dead);
	obs_weak_canvas_release(weak);

	obs_scene_release(scene);
	restore_main(main_canvas);
	drain();
}

static void gone_canvas_reads_zero(void **state)
{
	(void)state;
	obs_canvas_t *main_canvas = main_canvas_sized(1280, 720);

	obs_scene_t *scene = obs_scene_create("canvas size gone scene");
	assert_non_null(scene);
	obs_source_t *source = obs_scene_get_source(scene);

	obs_canvas_t *canvas = obs_canvas_create_private("canvas size gone", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 640;
	canvas->ovi.base_height = 360;
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);

	obs_weak_canvas_t *own = source->canvas;
	source->canvas = weak;
	expect_size(source, 640, 360, "another canvas");

	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	drain();
	obs_canvas_t *dead = obs_weak_canvas_get_canvas(weak);
	assert_null(dead);

	/* 0x0, with a main mix there to fall back on. */
	lend_mix(main_canvas, 800, 600);
	expect_size(source, 0, 0, "gone canvas");

	source->canvas = own;
	obs_weak_canvas_release(weak);
	obs_scene_release(scene);
	restore_main(main_canvas);
	drain();
}

static void group_child_reads_group_canvas(void **state)
{
	(void)state;
	obs_canvas_t *main_canvas = main_canvas_sized(1280, 720);
	obs_source_t *input = obs_source_create_private(INPUT_ID, "canvas size group input", NULL);
	assert_non_null(input);

	obs_scene_t *scene = obs_scene_create("canvas size group parent");
	assert_non_null(scene);
	obs_sceneitem_t *group_item = obs_scene_add_group(scene, "canvas size group");
	assert_non_null(group_item);
	obs_scene_t *group = obs_sceneitem_group_get_scene(group_item);
	obs_source_t *group_source = obs_scene_get_source(group);

	obs_canvas_t *canvas = obs_canvas_create_private("canvas size group canvas", NULL, 0);
	assert_non_null(canvas);
	canvas->ovi.base_width = 600;
	canvas->ovi.base_height = 0;
	obs_weak_canvas_t *weak = obs_canvas_get_weak_canvas(canvas);
	obs_weak_canvas_t *own = group_source->canvas;
	group_source->canvas = weak;

	/* The new item's scale_ref is the group canvas's size, each axis on its
	 * own. */
	obs_sceneitem_t *item = obs_scene_add(group, input);
	assert_non_null(item);
	assert_true(item->scale_ref.x == 600.0f && item->scale_ref.y == 0.0f);

	long before = strong_refs(canvas);
	struct vec2 pos;
	vec2_zero(&item->pos);
	obs_sceneitem_get_pos(item, &pos);
	assert_true(pos.x == 300.0f && pos.y == 0.0f);
	assert_int_equal(strong_refs(canvas), before);

	group_source->canvas = own;
	obs_weak_canvas_release(weak);
	obs_canvas_remove(canvas);
	obs_canvas_release(canvas);
	obs_scene_release(scene);
	obs_source_release(input);
	restore_main(main_canvas);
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
		cmocka_unit_test(own_canvas_size_is_read_at_each_call),
		cmocka_unit_test(main_canvas_scene_reads_main_canvas),
		cmocka_unit_test(reads_release_their_reference),
		cmocka_unit_test(gone_canvas_reads_zero),
		cmocka_unit_test(group_child_reads_group_canvas),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
