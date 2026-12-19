/* Characterization of render_item() and render_empty_item_transition() in
 * libobs/obs-scenes-item-render.c.h (#7313): how a scene item reaches the
 * canvas. An item without crop, scale filter, blend mode or sRGB-off is
 * drawn directly under its draw transform; any of those draws it through
 * its own texrender (created in the source's colour format, cleared white
 * for Darken, #1406), which is then drawn under the transform at the
 * cropped size. A running show transition of a visible item, or hide
 * transition of a hidden one, is drawn in place of the source, and a
 * source that has lost its size still renders its running transition so
 * that it runs out (#573). An item drawn through its texrender with sRGB
 * off is drawn without linear sRGB.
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

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <graphics/vec4.h>
#include <util/platform.h>

#define BOX_ID "scene_item_render_box"
#define PROBE_ID "scene_item_render_probe"
#define FLASH_ID "scene_item_render_flash"
#define FADE_ID "scene_item_render_fade"
#define CANVAS 128

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* a box of one grey level and alpha; "split" draws its left half black and
 * its right half at the level, "half" draws only its left half */

struct box {
	float level;
	float alpha;
	volatile long size;
	bool split;
	bool half;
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
	b->alpha = (float)obs_data_get_double(settings, "alpha");
	b->size = (long)obs_data_get_int(settings, "size");
	b->split = obs_data_get_bool(settings, "split");
	b->half = obs_data_get_bool(settings, "half");
	return b;
}

static void box_destroy(void *data)
{
	bfree(data);
}

static uint32_t box_size(void *data)
{
	return (uint32_t)os_atomic_load_long(&((struct box *)data)->size);
}

static void solid(float level, float alpha, float x, float y, uint32_t cx, uint32_t cy)
{
	gs_effect_t *effect = obs_get_base_effect(OBS_EFFECT_SOLID);
	struct vec4 color;
	vec4_set(&color, level, level, level, alpha);
	gs_effect_set_vec4(gs_effect_get_param_by_name(effect, "color"), &color);
	gs_matrix_push();
	gs_matrix_translate3f(x, y, 0.0f);
	while (gs_effect_loop(effect, "Solid"))
		gs_draw_sprite(NULL, 0, cx, cy);
	gs_matrix_pop();
}

static void box_render(void *data, gs_effect_t *effect)
{
	struct box *b = data;
	(void)effect;
	const uint32_t size = box_size(b);
	if (b->split) {
		solid(0.0f, 1.0f, 0.0f, 0.0f, size / 2, size);
		solid(b->level, b->alpha, (float)(size / 2), 0.0f, size - size / 2, size);
	} else if (b->half) {
		solid(b->level, b->alpha, 0.0f, 0.0f, size / 2, size);
	} else {
		solid(b->level, b->alpha, 0.0f, 0.0f, size, size);
	}
}

static obs_source_t *box_with(double level, double alpha, uint32_t size, bool split, bool half)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_double(settings, "level", level);
	obs_data_set_double(settings, "alpha", alpha);
	obs_data_set_int(settings, "size", size);
	obs_data_set_bool(settings, "split", split);
	obs_data_set_bool(settings, "half", half);
	obs_source_t *source = obs_source_create(BOX_ID, "box", settings, NULL);
	obs_data_release(settings);
	assert_non_null(source);
	return source;
}

static obs_source_t *box(double level, uint32_t size)
{
	return box_with(level, 1.0, size, false, false);
}

static void set_box_size(obs_source_t *source, long size)
{
	struct box *b = obs_obj_get_data(source);
	os_atomic_set_long(&b->size, size);
}

/* ------------------------------------------------------------------------- */
/* a white square that reports a colour space and records the render
 * target's format and the colour space it is rendered in */

#define PROBE_SIZE 32

struct probe {
	volatile long space;
	volatile long seen_format;
	volatile long seen_space;
};

static const char *probe_name(void *type_data)
{
	(void)type_data;
	return "probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	struct probe *p = bzalloc(sizeof(*p));
	p->space = GS_CS_SRGB;
	p->seen_format = -1;
	p->seen_space = -1;
	return p;
}

static void probe_destroy(void *data)
{
	bfree(data);
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return PROBE_SIZE;
}

static void probe_render(void *data, gs_effect_t *effect)
{
	struct probe *p = data;
	(void)effect;
	gs_texture_t *target = gs_get_render_target();
	os_atomic_set_long(&p->seen_format, target ? (long)gs_texture_get_color_format(target) : -2);
	os_atomic_set_long(&p->seen_space, (long)gs_get_color_space());
	solid(1.0f, 1.0f, 0.0f, 0.0f, PROBE_SIZE, PROBE_SIZE);
}

static enum gs_color_space probe_color_space(void *data, size_t count, const enum gs_color_space *preferred_spaces)
{
	(void)count;
	(void)preferred_spaces;
	return (enum gs_color_space)os_atomic_load_long(&((struct probe *)data)->space);
}

/* ------------------------------------------------------------------------- */
/* transitions: "flash" draws white over its size and never ends; "fade"
 * runs obs_transition_video_render(), which ends it when its time is up */

static volatile long flash_renders;
static volatile long fade_renders;
static volatile long fade_cx = -1;
static volatile long fade_cy = -1;

static const char *transition_name(void *type_data)
{
	(void)type_data;
	return "transition";
}

static void *transition_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void transition_destroy(void *data)
{
	(void)data;
}

static void flash_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	uint32_t cx, cy;
	obs_transition_get_size(data, &cx, &cy);
	os_atomic_inc_long(&flash_renders);
	solid(1.0f, 1.0f, 0.0f, 0.0f, cx, cy);
}

static void fade_callback(void *data, gs_texture_t *a, gs_texture_t *b, float t, uint32_t cx, uint32_t cy)
{
	(void)data;
	(void)a;
	(void)b;
	(void)t;
	(void)cx;
	(void)cy;
}

static void fade_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	uint32_t cx, cy;
	obs_transition_get_size(data, &cx, &cy);
	os_atomic_set_long(&fade_cx, (long)cx);
	os_atomic_set_long(&fade_cy, (long)cy);
	os_atomic_inc_long(&fade_renders);
	obs_transition_video_render(data, fade_callback);
}

static float mix_a(void *data, float t)
{
	(void)data;
	return 1.0f - t;
}

static float mix_b(void *data, float t)
{
	(void)data;
	return t;
}

static bool transition_audio_render(void *data, uint64_t *ts_out, struct obs_source_audio_mix *audio, uint32_t mixers,
				    size_t channels, size_t sample_rate)
{
	return obs_transition_audio_render(data, ts_out, audio, mixers, channels, sample_rate, mix_a, mix_b);
}

static bool video_transitioning(obs_source_t *transition)
{
	return os_atomic_load_bool(&transition->transitioning_video);
}

/* ------------------------------------------------------------------------- */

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

/* Waits for the video thread to tick the sources again: the scene's tick
 * resets each item's texrender, which is rendered into only once between
 * resets (gs_texrender_begin() refuses a second time). */
static void next_tick(void)
{
	uint32_t start = obs_get_total_frames();
	for (int i = 0; i < 500 && obs_get_total_frames() - start < 2; i++)
		os_sleep_ms(2);
}

/* Renders the scene into a cleared (transparent black) canvas, after a
 * tick, and reads it back into canvas[] and canvas_alpha[]. */
static void render_scene(obs_scene_t *scene)
{
	uint8_t *data;
	uint32_t linesize;
	bool read = false;

	next_tick();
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

static void crop_item(obs_sceneitem_t *item, int left, int top, int right, int bottom)
{
	struct obs_sceneitem_crop crop = {.left = left, .top = top, .right = right, .bottom = bottom};
	obs_sceneitem_set_crop(item, &crop);
}

/* ------------------------------------------------------------------------- */
/* placement */

/* With nothing that needs a texture the item is drawn directly, under its
 * draw transform: the position and scale apply, nothing around it. */
static void direct_item_drawn_at_its_draw_transform(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("direct");
	obs_source_t *fg = box(1.0, 32);
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);

	struct vec2 pos = {10.0f, 20.0f};
	struct vec2 scale = {1.5f, 1.5f};
	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_pos(item, &pos);
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_defer_update_end(item);

	render_scene(scene);

	/* 48 x 48 at (10, 20). */
	assert_int_equal(at(10, 20), 255);
	assert_int_equal(alpha_at(10, 20), 255);
	assert_int_equal(at(57, 67), 255);
	assert_int_equal(alpha_at(9, 20), 0);
	assert_int_equal(alpha_at(10, 19), 0);
	assert_int_equal(alpha_at(58, 20), 0);
	assert_int_equal(alpha_at(10, 68), 0);

	obs_scene_release(scene);
	obs_source_release(fg);
	settle();
}

/* A cropped item is rendered into its texrender translated by the crop and
 * drawn at the cropped size where the item is: of a box black on its left
 * half and white on its right, cropped by its left half and 8 rows at the
 * top, only white lands, 32 x 56 at the item's position. */
static void cropped_item_drawn_through_its_texrender(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("crop");
	obs_source_t *fg = box_with(1.0, 1.0, 64, true, false);
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);

	struct vec2 pos = {20.0f, 30.0f};
	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_pos(item, &pos);
	crop_item(item, 32, 8, 0, 0);
	obs_sceneitem_defer_update_end(item);

	render_scene(scene);

	for (int y = 30; y < 86; y += 5) {
		for (int x = 20; x < 52; x += 3) {
			if (at(x, y) != 255 || alpha_at(x, y) != 255) {
				fprintf(stderr, "(%d, %d): level %d alpha %d, expected white\n", x, y, at(x, y),
					alpha_at(x, y));
				fail();
			}
		}
	}
	assert_int_equal(at(51, 85), 255);
	assert_int_equal(alpha_at(19, 30), 0);
	assert_int_equal(alpha_at(20, 29), 0);
	assert_int_equal(alpha_at(52, 30), 0);
	assert_int_equal(alpha_at(20, 86), 0);

	obs_scene_release(scene);
	obs_source_release(fg);
	settle();
}

/* Darken draws its texrender with GS_BLEND_OP_MIN, so the texrender is
 * cleared white (#1406): where the source draws nothing the background
 * stays, where it draws the darker level wins. */
static void darken_clears_its_texrender_white(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("darken");
	obs_source_t *bg = box(0.5, CANVAS);
	obs_source_t *fg = box_with(0.25, 1.0, 64, false, true);
	assert_non_null(obs_scene_add(scene, bg));
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);
	obs_sceneitem_set_blending_mode(item, OBS_BLEND_DARKEN);

	render_scene(scene);
	const int drawn = at(16, 16);
	const int undrawn = at(48, 16);
	const int outside = at(96, 16);
	fprintf(stderr, "darken: drawn %d, undrawn half %d (alpha %d), outside %d\n", drawn, undrawn, alpha_at(48, 16),
		outside);

	/* min(0.25, 0.5): the box (sRGB 64, see test_scene_item_texture). */
	assert_level(drawn, 61, 67);
	/* min(white, 0.5): the background. A transparent black clear would
	 * draw black with alpha 0. */
	assert_int_equal(undrawn, outside);
	assert_level(undrawn, 125, 131);
	assert_int_equal(alpha_at(48, 16), 255);

	obs_scene_release(scene);
	obs_source_release(bg);
	obs_source_release(fg);
	settle();
}

/* ------------------------------------------------------------------------- */
/* transitions */

static obs_source_t *transition(const char *id, const char *name)
{
	obs_source_t *t = obs_source_create_private(id, name, NULL);
	assert_non_null(t);
	return t;
}

/* A visible item whose show transition runs draws the transition in place
 * of its source, directly or through its texrender; a hidden item whose
 * hide transition runs draws that one. Before either runs the source is
 * drawn. */
static void running_transition_drawn_in_place_of_the_source(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	for (int cropped = 0; cropped < 2; cropped++) {
		obs_scene_t *scene = obs_scene_create_private("transitions");
		obs_source_t *fg = box(0.25, 64);
		obs_source_t *show = transition(FLASH_ID, "show");
		obs_source_t *hide = transition(FLASH_ID, "hide");
		obs_sceneitem_t *item = obs_scene_add(scene, fg);
		assert_non_null(item);
		if (cropped)
			crop_item(item, 0, 0, 1, 0);

		render_scene(scene);
		fprintf(stderr, "cropped %d: source %d\n", cropped, at(32, 32));
		assert_level(at(32, 32), 61, 67);

		obs_sceneitem_set_transition(item, true, show);
		obs_sceneitem_set_transition(item, false, hide);
		obs_sceneitem_set_transition_duration(item, true, 60000);
		obs_sceneitem_set_transition_duration(item, false, 60000);

		obs_sceneitem_set_visible(item, false);
		assert_true(video_transitioning(hide));
		long before = os_atomic_load_long(&flash_renders);
		render_scene(scene);
		fprintf(stderr, "cropped %d: hiding %d\n", cropped, at(32, 32));
		assert_int_equal(at(32, 32), 255);
		assert_true(os_atomic_load_long(&flash_renders) == before + 1);

		obs_sceneitem_set_visible(item, true);
		assert_true(video_transitioning(show));
		assert_false(video_transitioning(hide));
		before = os_atomic_load_long(&flash_renders);
		render_scene(scene);
		fprintf(stderr, "cropped %d: showing %d\n", cropped, at(32, 32));
		assert_int_equal(at(32, 32), 255);
		assert_true(os_atomic_load_long(&flash_renders) == before + 1);

		/* Stopped for good, as the item does before another one. */
		obs_transition_force_stop(show);
		obs_transition_clear(show);

		obs_scene_release(scene);
		obs_source_release(show);
		obs_source_release(hide);
		obs_source_release(fg);
		settle();
	}
}

/* A cropped item of a source that lost its size (a Media Source cleared at
 * its end) is not drawn, but its running hide transition is still rendered,
 * at size 0, so it runs out (#573). */
static void sizeless_source_still_runs_its_hide_transition(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("empty");
	obs_source_t *fg = box(1.0, 64);
	obs_source_t *hide = transition(FADE_ID, "fade");
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);
	crop_item(item, 4, 4, 4, 4);
	obs_sceneitem_set_transition(item, false, hide);
	obs_sceneitem_set_transition_duration(item, false, 100);

	render_scene(scene);
	assert_int_equal(at(10, 10), 255);

	obs_sceneitem_set_visible(item, false);
	assert_true(video_transitioning(hide));
	uint32_t cx, cy;
	obs_transition_get_size(hide, &cx, &cy);
	assert_int_equal(cx, 64);
	set_box_size(fg, 0);

	const long before = os_atomic_load_long(&fade_renders);
	render_scene(scene);
	assert_true(os_atomic_load_long(&fade_renders) == before + 1);
	assert_int_equal(os_atomic_load_long(&fade_cx), 0);
	assert_int_equal(os_atomic_load_long(&fade_cy), 0);
	assert_int_equal(alpha_at(10, 10), 0);

	for (int i = 0; i < 200 && video_transitioning(hide); i++) {
		os_sleep_ms(10);
		render_scene(scene);
	}
	fprintf(stderr, "empty: %ld fade renders, transitioning %d\n", os_atomic_load_long(&fade_renders) - before,
		video_transitioning(hide));
	assert_false(video_transitioning(hide));

	obs_scene_release(scene);
	obs_source_release(hide);
	obs_source_release(fg);
	settle();
}

/* ------------------------------------------------------------------------- */
/* colour */

/* The texrender is made in the format of the source's colour space and
 * begun in that space; when the source's space changes it is made again in
 * the new format. */
static void texrender_follows_the_source_color_space(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_scene_t *scene = obs_scene_create_private("space");
	obs_source_t *src = obs_source_create(PROBE_ID, "probe", NULL, NULL);
	assert_non_null(src);
	struct probe *p = obs_obj_get_data(src);
	obs_sceneitem_t *item = obs_scene_add(scene, src);
	assert_non_null(item);
	crop_item(item, 1, 0, 0, 0);

	const enum gs_color_space spaces[] = {GS_CS_SRGB, GS_CS_709_EXTENDED, GS_CS_SRGB_16F, GS_CS_SRGB};
	const enum gs_color_format formats[] = {GS_RGBA, GS_RGBA16F, GS_RGBA16F, GS_RGBA};
	for (size_t i = 0; i < sizeof(spaces) / sizeof(spaces[0]); i++) {
		os_atomic_set_long(&p->space, (long)spaces[i]);
		render_scene(scene);
		const long format = os_atomic_load_long(&p->seen_format);
		const long space = os_atomic_load_long(&p->seen_space);
		fprintf(stderr, "space %d: rendered into format %ld in space %ld, canvas %d alpha %d\n", (int)spaces[i],
			format, space, at(8, 8), alpha_at(8, 8));
		assert_int_equal(format, (long)formats[i]);
		assert_int_equal(space, (long)spaces[i]);
		assert_true(alpha_at(8, 8) > 200);
		assert_int_equal(alpha_at(31, 8), 0);
	}

	obs_scene_release(scene);
	obs_source_release(src);
	settle();
}

/* Black at half alpha over white, drawn through the texrender: with linear
 * sRGB (the default method) the half lands in linear light, linear 0.5 or
 * sRGB 188; with sRGB off it lands on the stored values, 128. */
static int veil_over_white(enum obs_blending_method method)
{
	obs_scene_t *scene = obs_scene_create_private("veil");
	obs_source_t *bg = box(1.0, CANVAS);
	obs_source_t *fg = box_with(0.0, 0.5, CANVAS, false, false);
	assert_non_null(obs_scene_add(scene, bg));
	obs_sceneitem_t *item = obs_scene_add(scene, fg);
	assert_non_null(item);
	crop_item(item, 1, 0, 0, 0);
	obs_sceneitem_set_blending_method(item, method);

	render_scene(scene);
	const int level = at(CANVAS / 2, CANVAS / 2);
	assert_int_equal(alpha_at(CANVAS / 2, CANVAS / 2), 255);

	obs_scene_release(scene);
	obs_source_release(bg);
	obs_source_release(fg);
	settle();
	return level;
}

static void srgb_off_draws_without_linear_srgb(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	const int linear = veil_over_white(OBS_BLEND_METHOD_DEFAULT);
	const int off = veil_over_white(OBS_BLEND_METHOD_SRGB_OFF);
	fprintf(stderr, "veil: default %d, sRGB off %d\n", linear, off);
	assert_level(linear, 185, 191);
	assert_level(off, 125, 131);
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

	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai)) {
		fprintf(stderr, "skipped: obs_reset_audio failed\n");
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
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_SRGB,
		.get_name = probe_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.get_width = probe_size,
		.get_height = probe_size,
		.video_render = probe_render,
		.video_get_color_space = probe_color_space,
	};
	obs_register_source(&probe_info);

	struct obs_source_info flash_info = {
		.id = FLASH_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = transition_name,
		.create = transition_create,
		.destroy = transition_destroy,
		.video_render = flash_render,
		.audio_render = transition_audio_render,
	};
	obs_register_source(&flash_info);

	struct obs_source_info fade_info = {
		.id = FADE_ID,
		.type = OBS_SOURCE_TYPE_TRANSITION,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = transition_name,
		.create = transition_create,
		.destroy = transition_destroy,
		.video_render = fade_render,
		.audio_render = transition_audio_render,
	};
	obs_register_source(&fade_info);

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
		cmocka_unit_test(direct_item_drawn_at_its_draw_transform),
		cmocka_unit_test(cropped_item_drawn_through_its_texrender),
		cmocka_unit_test(darken_clears_its_texrender_white),
		cmocka_unit_test(running_transition_drawn_in_place_of_the_source),
		cmocka_unit_test(sizeless_source_still_runs_its_hide_transition),
		cmocka_unit_test(texrender_follows_the_source_color_space),
		cmocka_unit_test(srgb_off_draws_without_linear_srgb),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
