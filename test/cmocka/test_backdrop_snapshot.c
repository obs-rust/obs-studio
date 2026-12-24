/* The canvas snapshot that draw_backdrop() in libobs/obs-video.c.h hands a
 * backdrop-sampling input (docs/backdrop-sampling.md, #7398): two inputs
 * that request it are placed over a background on the main canvas and the
 * render thread draws them. The second placement must see the canvas as it
 * stands just before its own foreground, bit for bit, and taking that
 * snapshot is a texture copy, not a shader pass through the default effect
 * (#7451).
 *
 * The cases run on the real render thread of the main canvas, so they need
 * the OpenGL module and an X display (run under xvfb-run); they skip
 * without one. The backdrop dispatch lives in the Rust scene item render,
 * so they also skip against libobs-c-reference, whose C render_item()
 * never offers it. */

#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <graphics/vec4.h>
#include <util/platform.h>
#include <util/threading.h>

#define BOX_ID "backdrop_snapshot_box"
#define PROBE_ID "backdrop_snapshot_probe"
#define CANVAS 128
#define PROBE_SIZE 32
#define PIXELS (CANVAS * CANVAS * 4)

static bool obs_up;
static bool c_reference;

/* The loaded libobs is the C reference (Tier 2 runs it from its own
 * directory with LD_LIBRARY_PATH). */
static bool loaded_c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "libobs-c-reference") != NULL;
}

static void solid(float level, float x, float y, uint32_t cx, uint32_t cy)
{
	gs_effect_t *effect = obs_get_base_effect(OBS_EFFECT_SOLID);
	struct vec4 color;
	vec4_set(&color, level, level, level, 1.0f);
	gs_effect_set_vec4(gs_effect_get_param_by_name(effect, "color"), &color);
	gs_matrix_push();
	gs_matrix_translate3f(x, y, 0.0f);
	while (gs_effect_loop(effect, "Solid"))
		gs_draw_sprite(NULL, 0, cx, cy);
	gs_matrix_pop();
}

/* ------------------------------------------------------------------------- */
/* the background: black on the left half of the canvas, grey on the right */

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
}

static uint32_t box_size(void *data)
{
	(void)data;
	return CANVAS;
}

static void box_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	solid(0.0f, 0.0f, 0.0f, CANVAS / 2, CANVAS);
	solid(0.5f, (float)(CANVAS / 2), 0.0f, CANVAS / 2, CANVAS);
}

/* ------------------------------------------------------------------------- */
/* the capture: armed by a case, filled on the render thread within one
 * frame, from its first draw callback to its rendered callback. Everything
 * but the two flags belongs to the render thread from armed until done, and
 * to the case before and after (#7654). */

struct capture {
	volatile bool armed;
	volatile bool done;
	bool capturing;
	int placements;
	int width;
	int height;
	/* The first placement's callback leaves its snapshot in the default
	 * effect's "image"; what that holds when the second one starts. */
	gs_texture_t *sentinel;
	gs_texture_t *image_at_second;
	uint8_t snapshot[PIXELS];
	uint8_t canvas[PIXELS];
	bool snapshot_read;
	bool canvas_read;
};

static struct capture cap;

static bool read_texture(gs_texture_t *tex, uint8_t *out)
{
	if (!tex || gs_texture_get_width(tex) != CANVAS || gs_texture_get_height(tex) != CANVAS)
		return false;
	gs_stagesurf_t *stage = gs_stagesurface_create(CANVAS, CANVAS, gs_texture_get_color_format(tex));
	if (!stage)
		return false;
	gs_stage_texture(stage, tex);
	uint8_t *data;
	uint32_t linesize;
	bool read = false;
	if (gs_stagesurface_map(stage, &data, &linesize)) {
		for (int y = 0; y < CANVAS; y++)
			memcpy(out + (size_t)y * CANVAS * 4, data + (size_t)y * linesize, CANVAS * 4);
		gs_stagesurface_unmap(stage);
		read = true;
	}
	gs_stagesurface_destroy(stage);
	return read;
}

static gs_eparam_t *default_image(void)
{
	return gs_effect_get_param_by_name(obs_get_base_effect(OBS_EFFECT_DEFAULT), "image");
}

static gs_texture_t *texture_of(gs_eparam_t *param)
{
	gs_texture_t *tex = NULL;
	struct gs_shader_texture *val = gs_effect_get_val(param);
	if (val) {
		tex = val->tex;
		bfree(val);
	}
	return tex;
}

static void frame_begins(void *param, uint32_t cx, uint32_t cy)
{
	(void)param;
	(void)cx;
	(void)cy;
	cap.capturing = os_atomic_load_bool(&cap.armed) && !os_atomic_load_bool(&cap.done);
	if (!cap.capturing)
		return;
	cap.placements = 0;
	cap.width = 0;
	cap.height = 0;
	cap.sentinel = NULL;
	cap.image_at_second = NULL;
	memset(cap.snapshot, 0, sizeof(cap.snapshot));
	memset(cap.canvas, 0, sizeof(cap.canvas));
	cap.snapshot_read = false;
	cap.canvas_read = false;
}

static void frame_rendered(void *param)
{
	(void)param;
	if (!cap.capturing)
		return;
	cap.capturing = false;
	cap.canvas_read = read_texture(obs_get_main_texture(), cap.canvas);
	os_atomic_set_bool(&cap.armed, false);
	os_atomic_set_bool(&cap.done, true);
}

/* ------------------------------------------------------------------------- */
/* an input that requests the backdrop and draws a white square over it */

static const char *probe_name(void *type_data)
{
	(void)type_data;
	return "probe";
}

static void draw_backdrop(void *data, calldata_t *args)
{
	(void)data;
	if (!cap.capturing)
		return;
	const int placement = cap.placements++;
	if (placement == 0) {
		cap.sentinel = calldata_ptr(args, "texture");
		gs_effect_set_texture(default_image(), cap.sentinel);
	} else if (placement == 1) {
		cap.image_at_second = texture_of(default_image());
		gs_effect_set_texture(default_image(), NULL);
		cap.width = (int)calldata_int(args, "width");
		cap.height = (int)calldata_int(args, "height");
		cap.snapshot_read = read_texture(calldata_ptr(args, "texture"), cap.snapshot);
	}
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	proc_handler_add(obs_source_get_proc_handler(source),
			 "void obs_rust_draw_backdrop_v1(ptr texture, ptr transform, float crop_x, float crop_y, "
			 "int width, int height, int item_width, int item_height)",
			 draw_backdrop, source);
	calldata_t args = {0};
	calldata_set_ptr(&args, "source", source);
	calldata_set_bool(&args, "enabled", true);
	const bool supported = proc_handler_call(obs_get_proc_handler(), "obs_rust_enable_backdrop_v1", &args);
	calldata_free(&args);
	assert_true(supported);
	return source;
}

static void probe_destroy(void *data)
{
	(void)data;
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return PROBE_SIZE;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	solid(1.0f, 0.0f, 0.0f, PROBE_SIZE, PROBE_SIZE);
}

/* ------------------------------------------------------------------------- */

/* The second square overlaps the first and the split of the background. */
#define A_X 40
#define A_Y 40
#define B_X 56
#define B_Y 56

static bool inside(int x, int y, int left, int top)
{
	return x >= left && x < left + PROBE_SIZE && y >= top && y < top + PROBE_SIZE;
}

static const uint8_t *pixel(const uint8_t *image, int x, int y)
{
	return image + ((size_t)y * CANVAS + (size_t)x) * 4;
}

static obs_sceneitem_t *place(obs_scene_t *scene, obs_source_t *source, float x, float y)
{
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	assert_non_null(item);
	struct vec2 pos = {x, y};
	obs_sceneitem_set_pos(item, &pos);
	return item;
}

/* Renders one frame of the scene on the main canvas with the capture
 * armed. */
static void capture_frame(obs_scene_t *scene)
{
	/* The frame that takes the capture clears the rest. */
	os_atomic_set_bool(&cap.armed, false);
	os_atomic_set_bool(&cap.done, false);
	obs_set_output_source(0, obs_scene_get_source(scene));
	/* Let a frame with the scene in place go by before arming. */
	uint32_t start = obs_get_total_frames();
	for (int i = 0; i < 500 && obs_get_total_frames() - start < 2; i++)
		os_sleep_ms(10);
	os_atomic_set_bool(&cap.armed, true);
	for (int i = 0; i < 500 && !os_atomic_load_bool(&cap.done); i++)
		os_sleep_ms(10);
	obs_set_output_source(0, NULL);
	assert_true(os_atomic_load_bool(&cap.done));
}

static void second_placement_sees_the_canvas_bit_for_bit(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (c_reference) {
		fprintf(stderr, "skipped: the C reference draws no backdrop\n");
		skip();
	}

	obs_scene_t *scene = obs_scene_create_private("backdrop");
	obs_source_t *bg = obs_source_create_private(BOX_ID, "bg", NULL);
	obs_source_t *a = obs_source_create_private(PROBE_ID, "a", NULL);
	obs_source_t *b = obs_source_create_private(PROBE_ID, "b", NULL);
	assert_non_null(bg);
	assert_non_null(a);
	assert_non_null(b);
	place(scene, bg, 0.0f, 0.0f);
	place(scene, a, A_X, A_Y);
	place(scene, b, B_X, B_Y);

	capture_frame(scene);
	assert_int_equal(cap.placements, 2);
	assert_true(cap.snapshot_read);
	assert_true(cap.canvas_read);
	assert_int_equal(cap.width, CANVAS);
	assert_int_equal(cap.height, CANVAS);

	/* Outside the second square the frame did not change after the
	 * snapshot: every byte matches the finished canvas. */
	int mismatches = 0;
	for (int y = 0; y < CANVAS; y++) {
		for (int x = 0; x < CANVAS; x++) {
			if (inside(x, y, B_X, B_Y))
				continue;
			if (memcmp(pixel(cap.snapshot, x, y), pixel(cap.canvas, x, y), 4) != 0 && mismatches++ < 4) {
				const uint8_t *s = pixel(cap.snapshot, x, y);
				const uint8_t *c = pixel(cap.canvas, x, y);
				fprintf(stderr, "(%d, %d): snapshot %u %u %u %u, canvas %u %u %u %u\n", x, y, s[0],
					s[1], s[2], s[3], c[0], c[1], c[2], c[3]);
			}
		}
	}
	assert_int_equal(mismatches, 0);

	/* Under the second square: the first square where they overlap, and
	 * the background column elsewhere, as the canvas shows it below. */
	for (int y = B_Y; y < B_Y + PROBE_SIZE; y++) {
		for (int x = B_X; x < B_X + PROBE_SIZE; x++) {
			const uint8_t *s = pixel(cap.snapshot, x, y);
			const uint8_t *want = inside(x, y, A_X, A_Y) ? pixel(cap.canvas, A_X, A_Y)
								     : pixel(cap.canvas, x, CANVAS - 1);
			if (memcmp(s, want, 4) != 0) {
				fprintf(stderr, "(%d, %d) under the second square: %u %u %u %u, expected %u %u %u %u\n",
					x, y, s[0], s[1], s[2], s[3], want[0], want[1], want[2], want[3]);
				fail();
			}
		}
	}
	/* The two levels of the background and the white of the first. */
	assert_int_equal(pixel(cap.canvas, A_X, A_Y)[0], 255);
	assert_int_equal(pixel(cap.canvas, 8, CANVAS - 1)[3], 255);
	assert_true(pixel(cap.canvas, CANVAS - 8, CANVAS - 1)[0] > pixel(cap.canvas, 8, CANVAS - 1)[0]);

	obs_scene_release(scene);
	obs_source_release(bg);
	obs_source_release(a);
	obs_source_release(b);
	obs_wait_for_destroy_queue();
}

/* The snapshot is a copy: no placement draws the canvas through the
 * default effect. The first callback sets its "image"; a shader pass for
 * the second snapshot would bind the canvas there and clear it when its
 * technique ends. */
static void snapshot_runs_no_default_effect_pass(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	if (c_reference) {
		fprintf(stderr, "skipped: the C reference draws no backdrop\n");
		skip();
	}

	obs_scene_t *scene = obs_scene_create_private("backdrop-pass");
	obs_source_t *a = obs_source_create_private(PROBE_ID, "a", NULL);
	obs_source_t *b = obs_source_create_private(PROBE_ID, "b", NULL);
	assert_non_null(a);
	assert_non_null(b);
	place(scene, a, A_X, A_Y);
	place(scene, b, B_X, B_Y);

	capture_frame(scene);
	assert_int_equal(cap.placements, 2);
	assert_non_null(cap.sentinel);
	if (cap.image_at_second != cap.sentinel)
		fprintf(stderr, "the second snapshot ran the default effect: its image went from %p to %p\n",
			(void *)cap.sentinel, (void *)cap.image_at_second);
	assert_ptr_equal(cap.image_at_second, cap.sentinel);

	obs_scene_release(scene);
	obs_source_release(a);
	obs_source_release(b);
	obs_wait_for_destroy_queue();
}

/* ------------------------------------------------------------------------- */

static int setup(void **state)
{
	(void)state;
	c_reference = loaded_c_reference();
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = CANVAS,
		.base_height = CANVAS,
		.output_width = CANVAS,
		.output_height = CANVAS,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	struct obs_source_info box_info = {
		.id = BOX_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = box_name,
		.create = box_create,
		.destroy = box_destroy,
		.get_width = box_size,
		.get_height = box_size,
		.video_render = box_render,
	};
	obs_register_source(&box_info);

	struct obs_source_info probe_info = {
		.id = PROBE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.get_width = probe_size,
		.get_height = probe_size,
		.video_render = probe_render,
	};
	obs_register_source(&probe_info);

	/* A main render callback keeps the canvas rendering with no output
	 * or display (obs_video_can_skip_idle_render). */
	obs_add_main_render_callback(frame_begins, NULL);
	obs_add_main_rendered_callback(frame_rendered, NULL);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_main_rendered_callback(frame_rendered, NULL);
		obs_remove_main_render_callback(frame_begins, NULL);
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(second_placement_sees_the_canvas_bit_for_bit),
		cmocka_unit_test(snapshot_runs_no_default_effect_pass),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
