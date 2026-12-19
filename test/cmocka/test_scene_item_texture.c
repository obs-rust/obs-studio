/* Characterization of render_item_texture() in
 * libobs/obs-scenes-item-texture.c.h (#7308): how a scene item drawn through
 * its own texrender reaches the canvas. The item's texture is drawn once per
 * pass of the technique, with the effect its scale filter picks (Point's
 * sampler, the base dimension of the upscaling filters, the low-resolution
 * bilinear effect below half size), under the blend row of its blend mode,
 * at the texture's own size under the item's draw transform.
 *
 * Each case builds a private scene, renders its source into a canvas
 * texrender on the test thread (as the render thread does for a scene on an
 * output channel) and reads the canvas back. Core video needs a graphics
 * module and libobs needs an X display on Linux, so the cases skip without
 * one (run under xvfb-run). */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <graphics/vec4.h>
#include <util/platform.h>

#define BOX_ID "scene_item_texture_box"
#define STRIPES_ID "scene_item_texture_stripes"
#define CANVAS 128
#define STRIPES 64

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* an opaque box of one grey level and a given size */

struct box {
	float level;
	uint32_t size;
};

static const char *box_name(void *type_data)
{
	(void)type_data;
	return "box";
}

static void *box_create(obs_data_t *settings, obs_source_t *source)
{
	(void)source;
	struct box *b = bzalloc(sizeof(*b));
	b->level = (float)obs_data_get_double(settings, "level");
	b->size = (uint32_t)obs_data_get_int(settings, "size");
	return b;
}

static void box_destroy(void *data)
{
	bfree(data);
}

static uint32_t box_size(void *data)
{
	return ((struct box *)data)->size;
}

static void box_render(void *data, gs_effect_t *effect)
{
	struct box *b = data;
	(void)effect;
	gs_effect_t *solid = obs_get_base_effect(OBS_EFFECT_SOLID);
	struct vec4 color;
	vec4_set(&color, b->level, b->level, b->level, 1.0f);
	gs_effect_set_vec4(gs_effect_get_param_by_name(solid, "color"), &color);
	while (gs_effect_loop(solid, "Solid"))
		gs_draw_sprite(NULL, 0, b->size, b->size);
}

/* ------------------------------------------------------------------------- */
/* 1-pixel black and white vertical stripes */

struct stripes {
	gs_texture_t *tex;
};

static const char *stripes_name(void *type_data)
{
	(void)type_data;
	return "stripes";
}

static void *stripes_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	struct stripes *s = bzalloc(sizeof(*s));
	uint8_t *pixels = bmalloc(STRIPES * STRIPES * 4);
	for (int y = 0; y < STRIPES; y++) {
		for (int x = 0; x < STRIPES; x++) {
			uint8_t v = (x & 1) ? 255 : 0;
			uint8_t *p = pixels + ((size_t)y * STRIPES + x) * 4;
			p[0] = p[1] = p[2] = v;
			p[3] = 255;
		}
	}
	const uint8_t *planes[] = {pixels};
	obs_enter_graphics();
	s->tex = gs_texture_create(STRIPES, STRIPES, GS_RGBA, 1, planes, 0);
	obs_leave_graphics();
	bfree(pixels);
	return s;
}

static void stripes_destroy(void *data)
{
	struct stripes *s = data;
	obs_enter_graphics();
	gs_texture_destroy(s->tex);
	obs_leave_graphics();
	bfree(s);
}

static uint32_t stripes_size(void *data)
{
	(void)data;
	return STRIPES;
}

static void stripes_render(void *data, gs_effect_t *effect)
{
	struct stripes *s = data;
	(void)effect;
	gs_effect_t *def = obs_get_base_effect(OBS_EFFECT_DEFAULT);
	gs_effect_set_texture(gs_effect_get_param_by_name(def, "image"), s->tex);
	while (gs_effect_loop(def, "Draw"))
		gs_draw_sprite(s->tex, 0, STRIPES, STRIPES);
}

/* ------------------------------------------------------------------------- */

static obs_source_t *box(double level, uint32_t size)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_double(settings, "level", level);
	obs_data_set_int(settings, "size", size);
	obs_source_t *source = obs_source_create(BOX_ID, "box", settings, NULL);
	obs_data_release(settings);
	assert_non_null(source);
	return source;
}

/* Lets the video thread drop the references it takes while ticking, then
 * waits for the deferred destroys. */
static void settle(void)
{
	uint32_t start = obs_get_total_frames();
	for (int i = 0; i < 500 && obs_get_total_frames() - start < 2; i++)
		os_sleep_ms(10);
	obs_wait_for_destroy_queue();
}

/* The red channel of the canvas, row by row. */
static uint8_t canvas[CANVAS * CANVAS];
/* The alpha channel. */
static uint8_t canvas_alpha[CANVAS * CANVAS];

/* Renders the scene into a cleared (transparent black) canvas and reads it
 * back into canvas[] and canvas_alpha[]. */
static void render_scene(obs_scene_t *scene)
{
	uint8_t *data;
	uint32_t linesize;
	bool read = false;

	obs_enter_graphics();
	gs_texrender_t *tr = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(CANVAS, CANVAS, GS_RGBA);

	if (gs_texrender_begin(tr, CANVAS, CANVAS)) {
		struct vec4 clear;
		vec4_zero(&clear);
		gs_clear(GS_CLEAR_COLOR, &clear, 0.0f, 0);
		gs_ortho(0.0f, (float)CANVAS, 0.0f, (float)CANVAS, -100.0f, 100.0f);
		gs_blend_state_push();
		gs_reset_blend_state();
		obs_source_video_render(obs_scene_get_source(scene));
		gs_blend_state_pop();
		gs_texrender_end(tr);

		gs_stage_texture(stage, gs_texrender_get_texture(tr));
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			for (int y = 0; y < CANVAS; y++) {
				const uint8_t *row = data + (size_t)y * linesize;
				for (int x = 0; x < CANVAS; x++) {
					canvas[y * CANVAS + x] = row[x * 4];
					canvas_alpha[y * CANVAS + x] = row[x * 4 + 3];
				}
			}
			gs_stagesurface_unmap(stage);
			read = true;
		}
	}

	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
	assert_true(read);
}

/* v is within [lo, hi] (cmocka 1.x and 2.x both have assert_true). */
#define assert_level(v, lo, hi) assert_true((v) >= (lo) && (v) <= (hi))

static int at(int x, int y)
{
	return canvas[y * CANVAS + x];
}

static int alpha_at(int x, int y)
{
	return canvas_alpha[y * CANVAS + x];
}

/* ------------------------------------------------------------------------- */
/* blend modes */

/* Draws a box of level 0.25 with `mode` over an opaque background of level
 * 0.5 and returns the canvas level and alpha in the middle. */
static int blend_alpha(enum obs_blending_type mode, int *alpha)
{
	obs_scene_t *scene = obs_scene_create_private("blend");
	obs_source_t *bg = box(0.5, CANVAS);
	obs_source_t *fg = box(0.25, CANVAS);
	assert_non_null(obs_scene_add(scene, bg));
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);
	obs_sceneitem_set_blending_mode(item, mode);

	render_scene(scene);
	int level = at(CANVAS / 2, CANVAS / 2);
	*alpha = alpha_at(CANVAS / 2, CANVAS / 2);

	obs_scene_release(scene);
	obs_source_release(bg);
	obs_source_release(fg);
	settle();
	return level;
}

/* The level, with the alpha checked opaque. */
static int blend_over_background(enum obs_blending_type mode)
{
	int alpha;
	int level = blend_alpha(mode, &alpha);
	assert_int_equal(alpha, 255);
	return level;
}

/* Each mode reaches the canvas through its own row of the blend table. The
 * item is drawn with linear sRGB on (the default blending method), so the
 * row's factors and operation apply to the linear values of the two sRGB
 * levels, 0.25 (linear 0.0508) over 0.5 (linear 0.214), and the result is
 * stored as sRGB again. Within 3 levels of the measured value. */
static void blend_modes_draw_their_rows(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	const int lighten = blend_over_background(OBS_BLEND_LIGHTEN);
	const int normal = blend_over_background(OBS_BLEND_NORMAL);
	const int additive = blend_over_background(OBS_BLEND_ADDITIVE);
	const int screen = blend_over_background(OBS_BLEND_SCREEN);
	const int multiply = blend_over_background(OBS_BLEND_MULTIPLY);
	const int darken = blend_over_background(OBS_BLEND_DARKEN);
	int subtract_alpha;
	const int subtract = blend_alpha(OBS_BLEND_SUBTRACT, &subtract_alpha);
	fprintf(stderr,
		"lighten %d, normal %d, additive %d, subtract %d (alpha %d), screen %d, multiply %d, "
		"darken %d\n",
		lighten, normal, additive, subtract, subtract_alpha, screen, multiply, darken);

	/* Lighten: max(0.0508, 0.214) is the background. */
	assert_level(lighten, 125, 131);
	/* Normal: the opaque box covers it. */
	assert_level(normal, 61, 67);
	/* Darken: min(0.0508, 0.214) is the box. */
	assert_int_equal(darken, normal);
	/* Additive: 0.0508 + 0.214 = 0.265, sRGB 141. */
	assert_level(additive, 138, 144);
	/* Subtract: 0.214 - 0.0508 = 0.163, sRGB 113; the alpha too is
	 * subtracted, 1 - 1 (characterized, not endorsed). */
	assert_level(subtract, 110, 116);
	assert_int_equal(subtract_alpha, 0);
	/* Screen: 0.0508 + 0.214 * (1 - 0.0508) = 0.254, sRGB 139. */
	assert_level(screen, 136, 142);
	/* Multiply: 0.0508 * 0.214 + 0.214 * (1 - 1) = 0.0109, sRGB 27. */
	assert_level(multiply, 24, 30);
}

/* A mode outside the table draws with the Normal row (#6770). */
static void blend_mode_outside_the_table_draws_normal(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	const int normal = blend_over_background(OBS_BLEND_NORMAL);
	const int outside = blend_over_background((enum obs_blending_type)42);
	assert_int_equal(outside, normal);
}

/* ------------------------------------------------------------------------- */
/* scale filters */

struct picture {
	int min;
	int max;
	/* pixels neither black (< 16) nor white (> 239) */
	int between;
	double mean;
	int count;
};

/* Draws the stripes centred on the canvas, scaled by `scale` with
 * `filter`, and describes the middle of the item (a quarter of its size
 * from each edge). */
static struct picture stripes_scaled(enum obs_scale_type filter, float scale, uint8_t *copy)
{
	struct picture p = {255, 0, 0, 0.0, 0};
	obs_source_t *stripes = obs_source_create(STRIPES_ID, "stripes", NULL, NULL);
	assert_non_null(stripes);
	obs_scene_t *scene = obs_scene_create_private("filter");
	obs_sceneitem_t *item = obs_scene_add(scene, stripes);
	assert_non_null(item);

	struct vec2 pos = {CANVAS / 2.0f, CANVAS / 2.0f};
	struct vec2 sc = {scale, scale};
	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_alignment(item, OBS_ALIGN_CENTER);
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_scale(item, &sc);
	obs_sceneitem_set_scale_filter(item, filter);
	obs_sceneitem_defer_update_end(item);

	render_scene(scene);

	const int half = (int)(STRIPES * scale / 4.0f);
	double sum = 0.0;
	for (int y = CANVAS / 2 - half; y < CANVAS / 2 + half; y++) {
		for (int x = CANVAS / 2 - half; x < CANVAS / 2 + half; x++) {
			int v = at(x, y);
			if (v < p.min)
				p.min = v;
			if (v > p.max)
				p.max = v;
			if (v >= 16 && v <= 239)
				p.between++;
			sum += v;
			p.count++;
		}
	}
	p.mean = p.count ? sum / p.count : 0.0;
	if (copy)
		memcpy(copy, canvas, sizeof(canvas));

	obs_scene_release(scene);
	obs_source_release(stripes);
	settle();
	return p;
}

static void print_picture(const char *name, float scale, const struct picture *p)
{
	fprintf(stderr, "%s x%.2f: range %d-%d, mean %.1f, %d of %d pixels between black and white\n", name, scale,
		p->min, p->max, p->mean, p->between, p->count);
}

/* Point sets the point sampler on the effect's image: scaled up by a
 * fraction, every pixel is still black or white. */
static void point_keeps_hard_edges(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct picture p = stripes_scaled(OBS_SCALE_POINT, 2.5f, NULL);
	print_picture("point", 2.5f, &p);
	assert_true(p.count > 100);
	assert_int_equal(p.between, 0);
	assert_int_equal(p.min, 0);
	assert_int_equal(p.max, 255);
}

/* Bilinear draws with the default effect and its linear sampler: the same
 * upscale blends neighbouring stripes. */
static void bilinear_blends_stripes(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct picture p = stripes_scaled(OBS_SCALE_BILINEAR, 2.5f, NULL);
	print_picture("bilinear", 2.5f, &p);
	assert_true(p.between > p.count / 4);
	assert_true(p.mean > 150.0 && p.mean < 200.0);
}

/* Bicubic, Lanczos and Area draw with their own effects, which read the
 * texture's size from base_dimension and base_dimension_i (a missing size
 * gives a black or undefined picture). Bicubic and Lanczos keep the
 * stripes' light (linear mid grey is sRGB 187, the bilinear upscale is about
 * 177); Area scaled up on both axes draws its DrawUpscale technique. Each
 * picture differs from the others and from bilinear. */
static void upscaling_filters_get_the_texture_size(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	static uint8_t pictures[4][CANVAS * CANVAS];
	const enum obs_scale_type filters[] = {OBS_SCALE_BILINEAR, OBS_SCALE_BICUBIC, OBS_SCALE_LANCZOS,
					       OBS_SCALE_AREA};
	const char *names[] = {"bilinear", "bicubic", "lanczos", "area"};

	for (int i = 0; i < 4; i++) {
		struct picture p = stripes_scaled(filters[i], 2.5f, pictures[i]);
		print_picture(names[i], 2.5f, &p);
		assert_true(p.max > p.min + 64);
		if (filters[i] == OBS_SCALE_AREA) {
			/* DrawUpscale: each screen pixel covers at most two
			 * texels, so only the pixels on a stripe edge blend
			 * (Point blends none). */
			assert_true(p.between > 0 && p.between < p.count / 2);
			assert_true(p.mean > 120.0 && p.mean < 160.0);
		} else {
			assert_true(p.between > p.count / 2);
			assert_true(p.mean > 140.0 && p.mean < 215.0);
		}
	}

	for (int i = 0; i < 4; i++) {
		for (int j = i + 1; j < 4; j++) {
			long diff = 0;
			for (size_t k = 0; k < sizeof(pictures[i]); k++)
				diff += labs((long)pictures[i][k] - (long)pictures[j][k]);
			fprintf(stderr, "%s vs %s: total difference %ld\n", names[i], names[j], diff);
			assert_true(diff > 1000);
		}
	}
}

/* Below half size every filter but Point draws with the low-resolution
 * bilinear effect, which averages the stripes to an even grey: linear 0.5,
 * sRGB 187. */
static void below_half_size_averages(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	const enum obs_scale_type filters[] = {OBS_SCALE_BILINEAR, OBS_SCALE_BICUBIC, OBS_SCALE_LANCZOS,
					       OBS_SCALE_AREA};
	const char *names[] = {"bilinear", "bicubic", "lanczos", "area"};
	for (int i = 0; i < 4; i++) {
		struct picture p = stripes_scaled(filters[i], 0.25f, NULL);
		print_picture(names[i], 0.25f, &p);
		assert_true(p.count > 10);
		assert_true(p.mean > 175.0 && p.mean < 200.0);
		assert_true(p.max - p.min < 40);
	}
}

/* ------------------------------------------------------------------------- */
/* placement */

/* A cropped item is drawn through its texrender: the texture is the cropped
 * size and lands where the item's transform puts it, nothing around it. */
static void cropped_texture_lands_under_the_item_transform(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("crop");
	obs_source_t *fg = box(1.0, 64);
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);

	struct vec2 pos = {20.0f, 30.0f};
	struct obs_sceneitem_crop crop = {.left = 16, .top = 8, .right = 0, .bottom = 0};
	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_crop(item, &crop);
	obs_sceneitem_defer_update_end(item);

	render_scene(scene);

	/* 48 x 56 at (20, 30): its corners are drawn, the pixels next to them
	 * are not. */
	assert_int_equal(alpha_at(20, 30), 255);
	assert_int_equal(at(20, 30), 255);
	assert_int_equal(alpha_at(67, 30), 255);
	assert_int_equal(alpha_at(20, 85), 255);
	assert_int_equal(alpha_at(67, 85), 255);
	assert_int_equal(alpha_at(19, 30), 0);
	assert_int_equal(alpha_at(20, 29), 0);
	assert_int_equal(alpha_at(68, 30), 0);
	assert_int_equal(alpha_at(20, 86), 0);

	obs_scene_release(scene);
	obs_source_release(fg);
	settle();
}

/* ------------------------------------------------------------------------- */

static int setup(void **state)
{
	(void)state;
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

	struct obs_source_info stripes_info = {
		.id = STRIPES_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = stripes_name,
		.create = stripes_create,
		.destroy = stripes_destroy,
		.get_width = stripes_size,
		.get_height = stripes_size,
		.video_render = stripes_render,
	};
	obs_register_source(&stripes_info);

	/* Let the graphics thread get through its first frames before the
	 * cases render on its context. */
	for (int i = 0; i < 500 && obs_get_total_frames() < 3; i++)
		os_sleep_ms(10);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(blend_modes_draw_their_rows),
		cmocka_unit_test(blend_mode_outside_the_table_draws_normal),
		cmocka_unit_test(point_keeps_hard_edges),
		cmocka_unit_test(bilinear_blends_stripes),
		cmocka_unit_test(upscaling_filters_get_the_texture_size),
		cmocka_unit_test(below_half_size_averages),
		cmocka_unit_test(cropped_texture_lands_under_the_item_transform),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
