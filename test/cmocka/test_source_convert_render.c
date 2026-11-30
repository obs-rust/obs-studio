/* Characterize source_render() (#5976), the draw behind
 * obs_source_default_render() and obs_source_main_render(), through the real
 * libobs (hybrid and the C reference). It is hidden, so each case reaches it
 * through obs_source_video_render().
 *
 * A source whose colour space is in the target's class (SDR, extended
 * linear or scRGB) is drawn straight: its video_render runs once in the
 * target. Any other pair goes through color_space_texrender: created for the
 * source's format (dropped and made again when that format changes, kept
 * while it matches), begun at the source's base size in the source's own
 * colour space, cleared, and the source drawn into it; then the texture is
 * drawn into the target with the default effect, blended
 * GS_BLEND_ONE/GS_BLEND_INVSRCALPHA, the framebuffer sRGB flag restored. A
 * source of size 0 cannot begin the texrender and is not drawn at all.
 *
 * Each case renders on the test thread inside the graphics context, into a
 * CANVAS_SIZE target of the colour space the case picks, and records what
 * each video_render callback saw: the effect, gs_get_color_space() and the
 * viewport. The custom draw sources draw a solid colour of their own, so the
 * SDR targets are read back.
 *
 * Left to the Rust swap's Tier 1 and Tier 3: the profiler bracket, the
 * technique and multiplier picked, the order of every call. These are
 * characterized, not endorsed. Rendering needs a display, so the cases run
 * (under xvfb-run) on Linux and skip without one. */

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

#define CUSTOM_ID "convert_render_custom"
#define PLAIN_ID "convert_render_plain"
#define FRAME_SIZE 16
#define CANVAS_SIZE 64
#define MAX_DRAWS 4

static bool obs_up;

/* What the sources report: their colour space and their size. */
static enum gs_color_space source_space = GS_CS_SRGB;
static uint32_t source_size = FRAME_SIZE;

/* ------------------------------------------------------------------------- */
/* what the callbacks saw */

struct draw {
	gs_effect_t *effect;
	enum gs_color_space space;
	struct gs_rect viewport;
};

static struct {
	int count;
	struct draw draw[MAX_DRAWS];
} drawn;

static void record(gs_effect_t *effect)
{
	if (drawn.count >= MAX_DRAWS)
		return;
	struct draw *d = &drawn.draw[drawn.count++];
	d->effect = effect;
	d->space = gs_get_color_space();
	gs_get_viewport(&d->viewport);
}

/* ------------------------------------------------------------------------- */
/* sources */

static const char *any_name(void *type_data)
{
	(void)type_data;
	return "convert render";
}

static void *keep_source(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void no_destroy(void *data)
{
	(void)data;
}

static uint32_t any_size(void *data)
{
	(void)data;
	return source_size;
}

static enum gs_color_space any_space(void *data, size_t count, const enum gs_color_space *preferred_spaces)
{
	(void)data;
	(void)count;
	(void)preferred_spaces;
	return source_space;
}

/* Custom draw: records, then fills its box with opaque red. */
static void custom_render(void *data, gs_effect_t *effect)
{
	(void)data;
	record(effect);
	gs_effect_t *solid = obs_get_base_effect(OBS_EFFECT_SOLID);
	struct vec4 red;
	vec4_set(&red, 1.0f, 0.0f, 0.0f, 1.0f);
	gs_effect_set_vec4(gs_effect_get_param_by_name(solid, "color"), &red);
	while (gs_effect_loop(solid, "Solid"))
		gs_draw_sprite(NULL, 0, source_size, source_size);
}

static void plain_render(void *data, gs_effect_t *effect)
{
	(void)data;
	record(effect);
}

static void settle(void)
{
	uint32_t start = obs_get_total_frames();
	for (int i = 0; i < 500 && obs_get_total_frames() - start < 2; i++)
		os_sleep_ms(10);
	obs_wait_for_destroy_queue();
}

/* What render() saw around the draw. */
static struct {
	gs_effect_t *base_default;
	bool fb_srgb_after;
	bool rendered;
	uint8_t px[CANVAS_SIZE * CANVAS_SIZE * 4];
} seen;

static const uint8_t *pixel(int x, int y)
{
	return seen.px + ((size_t)y * CANVAS_SIZE + (size_t)x) * 4;
}

/* Renders the source on the calling thread into a CANVAS_SIZE target of
 * colour space `target` (GS_RGBA for SDR, read back; GS_RGBA16F otherwise),
 * with the framebuffer sRGB flag set to `fb_srgb`, and clears what the
 * callbacks saw first. */
static void render(obs_source_t *source, enum gs_color_space target, bool fb_srgb)
{
	uint8_t *data;
	uint32_t linesize;
	const bool sdr = target == GS_CS_SRGB;

	memset(&drawn, 0, sizeof(drawn));
	memset(&seen, 0, sizeof(seen));
	obs_enter_graphics();
	seen.base_default = obs_get_base_effect(OBS_EFFECT_DEFAULT);
	gs_texrender_t *tr = gs_texrender_create(sdr ? GS_RGBA : GS_RGBA16F, GS_ZS_NONE);
	gs_stagesurf_t *stage = sdr ? gs_stagesurface_create(CANVAS_SIZE, CANVAS_SIZE, GS_RGBA) : NULL;

	if (gs_texrender_begin_with_color_space(tr, CANVAS_SIZE, CANVAS_SIZE, target)) {
		struct vec4 clear;
		vec4_zero(&clear);
		gs_clear(GS_CLEAR_COLOR, &clear, 0.0f, 0);
		gs_ortho(0.0f, (float)CANVAS_SIZE, 0.0f, (float)CANVAS_SIZE, -100.0f, 100.0f);
		gs_blend_state_push();
		gs_reset_blend_state();
		const bool previous_fb = gs_framebuffer_srgb_enabled();
		gs_enable_framebuffer_srgb(fb_srgb);
		obs_source_video_render(source);
		seen.fb_srgb_after = gs_framebuffer_srgb_enabled();
		gs_enable_framebuffer_srgb(previous_fb);
		gs_blend_state_pop();
		gs_texrender_end(tr);

		if (stage) {
			gs_stage_texture(stage, gs_texrender_get_texture(tr));
			if (gs_stagesurface_map(stage, &data, &linesize)) {
				for (int y = 0; y < CANVAS_SIZE; y++)
					memcpy(seen.px + (size_t)y * CANVAS_SIZE * 4, data + (size_t)y * linesize,
					       CANVAS_SIZE * 4);
				gs_stagesurface_unmap(stage);
				seen.rendered = true;
			}
		}
	}

	if (stage)
		gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
}

static obs_source_t *create(const char *id)
{
	obs_source_t *source = obs_source_create_private(id, id, NULL);
	assert_non_null(source);
	return source;
}

static void assert_viewport(const struct draw *d, int size)
{
	assert_int_equal(d->viewport.x, 0);
	assert_int_equal(d->viewport.y, 0);
	assert_int_equal(d->viewport.cx, size);
	assert_int_equal(d->viewport.cy, size);
}

static void assert_near(uint8_t value, int expected)
{
	if (abs((int)value - expected) > 2)
		fail_msg("%d is not within 2 of %d", value, expected);
}

/* Opaque colour (r, g, b) inside the source's box, nothing outside. The
 * custom draw source fills its box with red: drawn straight that stays
 * 0xff0000; through the texrender it is tonemapped (into the target's
 * class), which mixes in some green and blue. */
static void assert_box(int r, int g, int b)
{
	assert_true(seen.rendered);
	const uint8_t *in = pixel(FRAME_SIZE / 2, FRAME_SIZE / 2);
	assert_near(in[0], r);
	assert_near(in[1], g);
	assert_near(in[2], b);
	assert_int_equal(in[3], 255);
	const uint8_t *out = pixel(FRAME_SIZE + FRAME_SIZE / 2, FRAME_SIZE + FRAME_SIZE / 2);
	assert_int_equal(out[0] | out[1] | out[2] | out[3], 0);
}

static void reset(void)
{
	source_space = GS_CS_SRGB;
	source_size = FRAME_SIZE;
}

/* ------------------------------------------------------------------------- */
/* cases */

/* sRGB into sRGB: drawn straight into the target (its viewport), custom
 * draw with no effect, no texrender. */
static void same_space_draws_straight(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset();

	obs_source_t *source = create(CUSTOM_ID);
	render(source, GS_CS_SRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_null(drawn.draw[0].effect);
	assert_int_equal(drawn.draw[0].space, GS_CS_SRGB);
	assert_viewport(&drawn.draw[0], CANVAS_SIZE);
	assert_null(source->color_space_texrender);
	assert_box(0xff, 0x00, 0x00);
	assert_false(seen.fb_srgb_after);

	/* sRGB 16F is SDR too */
	source_space = GS_CS_SRGB_16F;
	render(source, GS_CS_SRGB, true);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].space, GS_CS_SRGB);
	assert_null(source->color_space_texrender);
	assert_true(seen.fb_srgb_after);

	obs_source_release(source);
	settle();
	reset();
}

/* Extended linear into sRGB: drawn into color_space_texrender (the source's
 * format, the source's base size, the source's colour space), and that
 * texture drawn into the target: opaque inside the box, nothing outside;
 * the framebuffer sRGB flag is back either way. */
static void hdr_into_sdr_draws_through_the_texrender(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset();

	obs_source_t *source = create(CUSTOM_ID);
	source_space = GS_CS_709_EXTENDED;
	render(source, GS_CS_SRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_null(drawn.draw[0].effect);
	assert_int_equal(drawn.draw[0].space, GS_CS_709_EXTENDED);
	assert_viewport(&drawn.draw[0], FRAME_SIZE);
	assert_non_null(source->color_space_texrender);
	assert_int_equal(gs_texrender_get_format(source->color_space_texrender), GS_RGBA16F);
	assert_box(0xd0, 0x3b, 0x20);
	assert_false(seen.fb_srgb_after);

	render(source, GS_CS_SRGB, true);
	assert_int_equal(drawn.count, 1);
	assert_box(0xd0, 0x3b, 0x20);
	assert_true(seen.fb_srgb_after);

	obs_source_release(source);
	settle();
	reset();
}

/* The texrender is kept while the source's format matches (scRGB is
 * GS_RGBA16F as extended linear is), and made again in the new format when
 * it does not. */
static void texrender_follows_the_source_format(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset();

	obs_source_t *source = create(CUSTOM_ID);
	source_space = GS_CS_709_EXTENDED;
	render(source, GS_CS_SRGB, false);
	gs_texrender_t *first = source->color_space_texrender;
	assert_non_null(first);

	render(source, GS_CS_SRGB, false);
	assert_ptr_equal(source->color_space_texrender, first);

	source_space = GS_CS_709_SCRGB;
	render(source, GS_CS_SRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].space, GS_CS_709_SCRGB);
	assert_ptr_equal(source->color_space_texrender, first);
	assert_int_equal(gs_texrender_get_format(source->color_space_texrender), GS_RGBA16F);
	assert_box(0x8b, 0x1d, 0x12);

	/* sRGB into extended linear: GS_RGBA */
	source_space = GS_CS_SRGB;
	render(source, GS_CS_709_EXTENDED, false);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].space, GS_CS_SRGB);
	assert_viewport(&drawn.draw[0], FRAME_SIZE);
	assert_non_null(source->color_space_texrender);
	assert_int_equal(gs_texrender_get_format(source->color_space_texrender), GS_RGBA);

	/* back in the target's class: drawn straight, the texrender kept */
	gs_texrender_t *kept = source->color_space_texrender;
	render(source, GS_CS_SRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_viewport(&drawn.draw[0], CANVAS_SIZE);
	assert_ptr_equal(source->color_space_texrender, kept);

	obs_source_release(source);
	settle();
	reset();
}

/* A plain source goes through obs_source_default_render(): converted, it
 * still gets the default effect, into scRGB and out of it. */
static void default_render_converts_with_the_default_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset();

	obs_source_t *source = create(PLAIN_ID);
	render(source, GS_CS_709_SCRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_ptr_equal(drawn.draw[0].effect, seen.base_default);
	assert_int_equal(drawn.draw[0].space, GS_CS_SRGB);
	assert_viewport(&drawn.draw[0], FRAME_SIZE);
	assert_int_equal(gs_texrender_get_format(source->color_space_texrender), GS_RGBA);

	source_space = GS_CS_709_SCRGB;
	render(source, GS_CS_SRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_ptr_equal(drawn.draw[0].effect, seen.base_default);
	assert_int_equal(drawn.draw[0].space, GS_CS_709_SCRGB);
	assert_int_equal(gs_texrender_get_format(source->color_space_texrender), GS_RGBA16F);

	/* same class: straight, with the default effect */
	render(source, GS_CS_709_SCRGB, false);
	assert_int_equal(drawn.count, 1);
	assert_ptr_equal(drawn.draw[0].effect, seen.base_default);
	assert_int_equal(drawn.draw[0].space, GS_CS_709_SCRGB);
	assert_viewport(&drawn.draw[0], CANVAS_SIZE);

	obs_source_release(source);
	settle();
	reset();
}

/* A source of size 0 that needs converting: the texrender is made but
 * cannot begin, so the source is not drawn and nothing reaches the
 * target. */
static void zero_size_source_is_not_drawn(void **state)
{
	(void)state;
	if (!obs_up)
		skip();
	reset();

	obs_source_t *source = create(CUSTOM_ID);
	source_space = GS_CS_709_EXTENDED;
	source_size = 0;
	render(source, GS_CS_SRGB, true);
	assert_int_equal(drawn.count, 0);
	assert_non_null(source->color_space_texrender);
	assert_true(seen.rendered);
	const uint8_t *in = pixel(FRAME_SIZE / 2, FRAME_SIZE / 2);
	assert_int_equal(in[0] | in[1] | in[2] | in[3], 0);
	assert_true(seen.fb_srgb_after);

	obs_source_release(source);
	settle();
	reset();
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

	struct obs_source_info custom = {
		.id = CUSTOM_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW,
		.get_name = any_name,
		.create = keep_source,
		.destroy = no_destroy,
		.get_width = any_size,
		.get_height = any_size,
		.video_render = custom_render,
		.video_get_color_space = any_space,
	};
	obs_register_source(&custom);

	struct obs_source_info plain = custom;
	plain.id = PLAIN_ID;
	plain.output_flags = OBS_SOURCE_VIDEO;
	plain.video_render = plain_render;
	obs_register_source(&plain);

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
		cmocka_unit_test(same_space_draws_straight),
		cmocka_unit_test(hdr_into_sdr_draws_through_the_texrender),
		cmocka_unit_test(texrender_follows_the_source_format),
		cmocka_unit_test(default_render_converts_with_the_default_effect),
		cmocka_unit_test(zero_size_source_is_not_drawn),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
