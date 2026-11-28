/* obs_source_default_render() called directly, through the real libobs
 * (#5893).
 *
 * The main render path and the filter skips reach it only for sources
 * without OBS_SOURCE_CUSTOM_DRAW, and their tests see its pixels, not its
 * steps. This test pins them on the graphics thread of a running OBS:
 *
 * - a source with data is drawn once (the default "Draw" technique has one
 *   pass) with the core's default effect, while that effect and its "Draw"
 *   technique are current; afterwards no effect or technique is current and
 *   the effect's parameter values are cleared (gs_technique_end());
 * - a source whose create failed (no data) is not drawn, and no technique
 *   is begun or ended: the default effect's parameter values stay set. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <graphics/vec4.h>
#include <util/platform.h>

#define DRAWN_ID "default_render_drawn"
#define NO_DATA_ID "default_render_no_data"
#define CANVAS_SIZE 32
#define TEX_SIZE 4

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* what the source's video_render saw */

static struct {
	int renders;
	gs_effect_t *handed;
	gs_effect_t *current_effect;
	gs_technique_t *current_technique;
} seen;

static gs_texture_t *green;

static const char *drawn_name(void *type_data)
{
	(void)type_data;
	return "drawn";
}

static void *drawn_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void *no_data_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void drawn_destroy(void *data)
{
	(void)data;
}

static uint32_t drawn_size(void *data)
{
	(void)data;
	return CANVAS_SIZE;
}

/* Records the effect it is handed and what is current, then draws the
 * green texture over the canvas with the handed effect. */
static void drawn_render(void *data, gs_effect_t *effect)
{
	(void)data;
	seen.renders++;
	seen.handed = effect;
	seen.current_effect = gs_get_effect();
	seen.current_technique = effect ? gs_effect_get_current_technique(effect) : NULL;
	if (effect) {
		gs_effect_set_texture(gs_effect_get_param_by_name(effect, "image"), green);
		gs_draw_sprite(green, 0, CANVAS_SIZE, CANVAS_SIZE);
	}
}

/* ------------------------------------------------------------------------- */
/* the call */

struct outcome {
	int green;
	int drawn;
	gs_effect_t *effect_after;
	gs_technique_t *technique_after;
	size_t multiplier_size_after;
};

/* Sets the default effect's "multiplier", then calls
 * obs_source_default_render(source) inside a CANVAS_SIZE texrender on this
 * thread, and reads what is current and drawn afterwards. */
static struct outcome default_render_into_canvas(obs_source_t *source)
{
	struct outcome out = {0};
	uint8_t *data;
	uint32_t linesize;

	memset(&seen, 0, sizeof(seen));

	obs_enter_graphics();
	gs_effect_t *def = obs_get_base_effect(OBS_EFFECT_DEFAULT);
	gs_eparam_t *multiplier = gs_effect_get_param_by_name(def, "multiplier");
	gs_texrender_t *tr = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(CANVAS_SIZE, CANVAS_SIZE, GS_RGBA);

	if (gs_texrender_begin(tr, CANVAS_SIZE, CANVAS_SIZE)) {
		struct vec4 clear;
		vec4_zero(&clear);
		gs_clear(GS_CLEAR_COLOR, &clear, 0.0f, 0);
		gs_ortho(0.0f, (float)CANVAS_SIZE, 0.0f, (float)CANVAS_SIZE, -100.0f, 100.0f);
		gs_blend_state_push();
		gs_reset_blend_state();

		gs_effect_set_float(multiplier, 1.0f);
		obs_source_default_render(source);
		out.effect_after = gs_get_effect();
		out.technique_after = gs_effect_get_current_technique(def);
		out.multiplier_size_after = gs_effect_get_val_size(multiplier);

		gs_blend_state_pop();
		gs_texrender_end(tr);

		gs_stage_texture(stage, gs_texrender_get_texture(tr));
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			for (int y = 0; y < CANVAS_SIZE; y++) {
				const uint8_t *row = data + (size_t)y * linesize;
				for (int x = 0; x < CANVAS_SIZE; x++) {
					const uint8_t *p = row + x * 4;
					if (p[0] == 0 && p[1] == 255 && p[2] == 0 && p[3] == 255)
						out.green++;
					if (p[3] != 0)
						out.drawn++;
				}
			}
			gs_stagesurface_unmap(stage);
		}
	}

	/* Leave the default effect as the next draw expects it: no value set. */
	gs_technique_t *draw = gs_effect_get_technique(def, "Draw");
	gs_technique_begin(draw);
	gs_technique_end(draw);

	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
	return out;
}

/* ------------------------------------------------------------------------- */
/* cases */

/* A source with data: drawn once, with the default effect and its "Draw"
 * technique current; then neither is current and the values are cleared. */
static void draws_with_default_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = obs_source_create_private(DRAWN_ID, "drawn", NULL);
	assert_non_null(source);

	struct outcome out = default_render_into_canvas(source);

	obs_enter_graphics();
	gs_effect_t *def = obs_get_base_effect(OBS_EFFECT_DEFAULT);
	gs_technique_t *draw = gs_effect_get_technique(def, "Draw");
	obs_leave_graphics();

	fprintf(stderr, "drawn: %d render(s), %d green of %d drawn pixels\n", seen.renders, out.green, out.drawn);
	assert_int_equal(seen.renders, 1);
	assert_ptr_equal(seen.handed, def);
	assert_ptr_equal(seen.current_effect, def);
	assert_non_null(draw);
	assert_ptr_equal(seen.current_technique, draw);
	assert_null(out.effect_after);
	assert_null(out.technique_after);
	assert_int_equal(out.multiplier_size_after, 0);
	assert_int_equal(out.green, CANVAS_SIZE * CANVAS_SIZE);
	assert_int_equal(out.drawn, CANVAS_SIZE * CANVAS_SIZE);

	obs_source_release(source);
}

/* A source whose create failed has no data: nothing is drawn, no technique
 * is begun or ended (the value set before the call stays). */
static void skips_source_without_data(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = obs_source_create_private(NO_DATA_ID, "no data", NULL);
	assert_non_null(source);
	assert_null(obs_obj_get_data(source));

	struct outcome out = default_render_into_canvas(source);

	fprintf(stderr, "no data: %d render(s), %d drawn pixels, multiplier value %zu byte(s)\n", seen.renders,
		out.drawn, out.multiplier_size_after);
	assert_int_equal(seen.renders, 0);
	assert_null(out.effect_after);
	assert_null(out.technique_after);
	assert_int_equal(out.multiplier_size_after, sizeof(float));
	assert_int_equal(out.drawn, 0);

	obs_source_release(source);
}

static int setup(void **state)
{
	(void)state;
	/* obs_startup() needs a display on Linux (run under xvfb-run); the
	 * cases skip without one. */
	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = CANVAS_SIZE,
		.base_height = CANVAS_SIZE,
		.output_width = CANVAS_SIZE,
		.output_height = CANVAS_SIZE,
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

	struct obs_source_info drawn = {
		.id = DRAWN_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = drawn_name,
		.create = drawn_create,
		.destroy = drawn_destroy,
		.get_width = drawn_size,
		.get_height = drawn_size,
		.video_render = drawn_render,
	};
	obs_register_source(&drawn);

	struct obs_source_info no_data = drawn;
	no_data.id = NO_DATA_ID;
	no_data.create = no_data_create;
	obs_register_source(&no_data);

	static uint8_t pixels[TEX_SIZE * TEX_SIZE * 4];
	for (size_t i = 0; i < TEX_SIZE * TEX_SIZE; i++) {
		pixels[i * 4 + 1] = 255;
		pixels[i * 4 + 3] = 255;
	}
	const uint8_t *planes[] = {pixels};
	obs_enter_graphics();
	green = gs_texture_create(TEX_SIZE, TEX_SIZE, GS_RGBA, 1, planes, 0);
	obs_leave_graphics();
	if (!green) {
		fprintf(stderr, "skipped: gs_texture_create failed\n");
		obs_shutdown();
		obs_up = false;
		return 0;
	}

	/* Let the graphics thread get through its first frames before the
	 * cases render on its context. */
	for (int i = 0; i < 500 && obs_get_total_frames() < 3; i++)
		os_sleep_ms(10);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_enter_graphics();
		gs_texture_destroy(green);
		obs_leave_graphics();
		obs_shutdown();
	}
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(draws_with_default_effect),
		cmocka_unit_test(skips_source_without_data),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
