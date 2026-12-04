/* Characterize obs_source_main_render() and obs_source_render_filters()
 * (#5972), the two draws obs_source_video_render() makes, through the real
 * libobs (hybrid and the C reference). Both are hidden, so each case reaches
 * them through obs_source_video_render().
 *
 * obs_source_main_render() gives a source that is not a filter, has no
 * filters and is not OBS_SOURCE_CUSTOM_DRAW to obs_source_default_render(),
 * which draws it with the default effect; any other source with data gets
 * the current effect (gs_get_effect()), or NULL when it is custom draw. A
 * source without OBS_SOURCE_SRGB draws with the linear sRGB flag cleared,
 * and the flag is restored afterwards; an sRGB-aware source keeps it. A
 * source without data draws nothing. obs_source_render_filters() draws the
 * first filter holding one more reference to it, with rendering_filter set
 * on its parent.
 *
 * Each case renders on the test thread inside the graphics context, inside
 * a technique of the solid effect, so the current effect is that effect,
 * and records the effect and the linear sRGB flag each video_render
 * callback saw.
 *
 * Left to the Rust swap's Tier 1 and Tier 3: the order in which the fields
 * are read and the lock. These are characterized, not endorsed. Rendering
 * needs a display, so the cases run (under xvfb-run) on Linux and skip
 * without one. */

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

#define PLAIN_ID "render_draws_plain"
#define SRGB_ID "render_draws_srgb"
#define CUSTOM_ID "render_draws_custom"
#define NO_DATA_ID "render_draws_no_data"
#define SKIP_FILTER_ID "render_draws_skip_filter"
#define PASS_FILTER_ID "render_draws_pass_filter"
#define FRAME_SIZE 16
#define CANVAS_SIZE 64
#define MAX_DRAWS 8

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* what the callbacks saw */

struct draw {
	/* 'P' a plain source, 'F' a filter */
	char who;
	/* the effect the callback was given */
	gs_effect_t *effect;
	/* gs_get_linear_srgb() inside the callback */
	bool linear_srgb;
	/* the source's own reference count while it drew */
	long refs;
	/* its filter parent's rendering_filter, false without a parent */
	bool parent_rendering_filter;
};

static struct {
	int count;
	struct draw draw[MAX_DRAWS];
} drawn;

static void record(char who, obs_source_t *source, gs_effect_t *effect)
{
	if (drawn.count >= MAX_DRAWS)
		return;
	struct draw *d = &drawn.draw[drawn.count++];
	d->who = who;
	d->effect = effect;
	d->linear_srgb = gs_get_linear_srgb();
	d->refs = os_atomic_load_long(&source->context.control->ref.refs);
	d->parent_rendering_filter = source->filter_parent && source->filter_parent->rendering_filter;
}

static long refs_of(obs_source_t *source)
{
	return os_atomic_load_long(&source->context.control->ref.refs);
}

/* ------------------------------------------------------------------------- */
/* sources */

static const char *any_name(void *type_data)
{
	(void)type_data;
	return "video render draws";
}

static void *keep_source(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

/* create fails: the source is kept, without data */
static void *no_data(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	return NULL;
}

static void no_destroy(void *data)
{
	(void)data;
}

static uint32_t any_size(void *data)
{
	(void)data;
	return FRAME_SIZE;
}

static void plain_render(void *data, gs_effect_t *effect)
{
	record('P', data, effect);
}

/* The filter records, then skips itself (draws its parent's main render). */
static void skip_filter_render(void *data, gs_effect_t *effect)
{
	record('F', data, effect);
	obs_source_skip_video_filter(data);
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

/* What render() saw around the draw. */
static struct {
	gs_effect_t *solid;
	gs_effect_t *base_default;
	/* gs_get_linear_srgb() right after obs_source_video_render() */
	bool linear_srgb_after;
} seen;

/* Renders the source into a CANVAS_SIZE texture on the calling thread,
 * inside a technique of the solid effect and with the linear sRGB flag set
 * to `linear_srgb`, and clears what the callbacks saw first. */
static void render(obs_source_t *source, bool linear_srgb)
{
	memset(&drawn, 0, sizeof(drawn));
	obs_enter_graphics();
	seen.solid = obs_get_base_effect(OBS_EFFECT_SOLID);
	seen.base_default = obs_get_base_effect(OBS_EFFECT_DEFAULT);
	gs_texrender_t *tr = gs_texrender_create(GS_RGBA, GS_ZS_NONE);

	if (gs_texrender_begin(tr, CANVAS_SIZE, CANVAS_SIZE)) {
		struct vec4 clear;
		vec4_zero(&clear);
		gs_clear(GS_CLEAR_COLOR, &clear, 0.0f, 0);
		gs_ortho(0.0f, (float)CANVAS_SIZE, 0.0f, (float)CANVAS_SIZE, -100.0f, 100.0f);
		gs_blend_state_push();
		gs_reset_blend_state();

		const bool previous = gs_get_linear_srgb();
		gs_set_linear_srgb(linear_srgb);
		gs_technique_t *tech = gs_effect_get_technique(seen.solid, "Solid");
		gs_technique_begin(tech);
		obs_source_video_render(source);
		gs_technique_end(tech);
		seen.linear_srgb_after = gs_get_linear_srgb();
		gs_set_linear_srgb(previous);

		gs_blend_state_pop();
		gs_texrender_end(tr);
	}

	gs_texrender_destroy(tr);
	obs_leave_graphics();
}

static obs_source_t *create(const char *id)
{
	obs_source_t *source = obs_source_create_private(id, id, NULL);
	assert_non_null(source);
	return source;
}

/* ------------------------------------------------------------------------- */
/* obs_source_main_render() */

/* Not a filter, no filters, not custom draw: obs_source_default_render()
 * draws it with the default effect. Without OBS_SOURCE_SRGB it draws with
 * the linear sRGB flag cleared, and the flag is back afterwards. */
static void plain_source_draws_with_the_default_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(PLAIN_ID);
	render(source, true);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_ptr_equal(drawn.draw[0].effect, seen.base_default);
	assert_false(drawn.draw[0].linear_srgb);
	assert_true(seen.linear_srgb_after);

	render(source, false);
	assert_int_equal(drawn.count, 1);
	assert_false(drawn.draw[0].linear_srgb);
	assert_false(seen.linear_srgb_after);
	obs_source_release(source);
	settle();
}

/* OBS_SOURCE_SRGB: the flag is left as the caller set it, either way. */
static void srgb_aware_source_keeps_the_linear_srgb_flag(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(SRGB_ID);
	render(source, true);
	assert_int_equal(drawn.count, 1);
	assert_ptr_equal(drawn.draw[0].effect, seen.base_default);
	assert_true(drawn.draw[0].linear_srgb);
	assert_true(seen.linear_srgb_after);

	render(source, false);
	assert_int_equal(drawn.count, 1);
	assert_false(drawn.draw[0].linear_srgb);
	assert_false(seen.linear_srgb_after);
	obs_source_release(source);
	settle();
}

/* OBS_SOURCE_CUSTOM_DRAW: no default effect, and NULL instead of the
 * current effect. */
static void custom_draw_source_gets_no_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(CUSTOM_ID);
	render(source, true);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_null(drawn.draw[0].effect);
	assert_false(drawn.draw[0].linear_srgb);
	assert_true(seen.linear_srgb_after);
	obs_source_release(source);
	settle();
}

/* A source with a filter: obs_source_render_filters() draws the filter
 * with one more reference than the chain's own and rendering_filter set on
 * the parent. The filter (it has a parent) draws through its main render
 * with the current effect and the linear sRGB flag cleared; it skips
 * itself, and obs_source_skip_video_filter() draws the parent (not custom
 * draw) with obs_source_default_render(), so with the default effect. */
static void filters_draw_with_the_current_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *filter = create(SKIP_FILTER_ID);
	obs_source_filter_add(parent, filter);
	const long filter_refs = refs_of(filter);

	render(parent, true);
	assert_int_equal(drawn.count, 2);
	assert_int_equal(drawn.draw[0].who, 'F');
	assert_ptr_equal(drawn.draw[0].effect, seen.solid);
	assert_false(drawn.draw[0].linear_srgb);
	assert_true(drawn.draw[0].parent_rendering_filter);
	/* the chain's reference and the filter's own render's */
	assert_int_equal(drawn.draw[0].refs, filter_refs + 2);
	assert_int_equal(drawn.draw[1].who, 'P');
	assert_ptr_equal(drawn.draw[1].effect, seen.base_default);
	assert_true(seen.linear_srgb_after);
	assert_false(parent->rendering_filter);
	assert_int_equal(refs_of(filter), filter_refs);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
}

/* A filter without video_render draws its target, the parent, which has
 * filters: its main render gives it the current effect, not the default
 * one, with the linear sRGB flag cleared. */
static void a_source_with_filters_gets_the_current_effect(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *filter = create(PASS_FILTER_ID);
	obs_source_filter_add(parent, filter);

	render(parent, true);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_ptr_equal(drawn.draw[0].effect, seen.solid);
	assert_false(drawn.draw[0].linear_srgb);
	assert_true(seen.linear_srgb_after);
	assert_false(parent->rendering_filter);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
}

/* A custom draw parent without data, reached through a filter rendered on
 * its own: the filter draws with the current effect and skips itself, and
 * obs_source_skip_video_filter() gives the parent (custom draw, with a
 * video_render) to its main render, which draws nothing without data; the
 * flag is back afterwards. */
static void source_without_data_draws_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(NO_DATA_ID);
	assert_null(parent->context.data);
	obs_source_t *filter = create(SKIP_FILTER_ID);
	obs_source_filter_add(parent, filter);

	render(filter, true);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'F');
	assert_ptr_equal(drawn.draw[0].effect, seen.solid);
	assert_false(drawn.draw[0].linear_srgb);
	assert_false(drawn.draw[0].parent_rendering_filter);
	assert_true(seen.linear_srgb_after);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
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

	struct obs_source_info plain = {
		.id = PLAIN_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = any_name,
		.create = keep_source,
		.destroy = no_destroy,
		.get_width = any_size,
		.get_height = any_size,
		.video_render = plain_render,
	};
	obs_register_source(&plain);

	struct obs_source_info srgb = plain;
	srgb.id = SRGB_ID;
	srgb.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_SRGB;
	obs_register_source(&srgb);

	struct obs_source_info custom = plain;
	custom.id = CUSTOM_ID;
	custom.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW;
	obs_register_source(&custom);

	struct obs_source_info none = plain;
	none.id = NO_DATA_ID;
	none.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW;
	none.create = no_data;
	obs_register_source(&none);

	struct obs_source_info skip_filter = {
		.id = SKIP_FILTER_ID,
		.type = OBS_SOURCE_TYPE_FILTER,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = any_name,
		.create = keep_source,
		.destroy = no_destroy,
		.video_render = skip_filter_render,
	};
	obs_register_source(&skip_filter);

	struct obs_source_info pass_filter = skip_filter;
	pass_filter.id = PASS_FILTER_ID;
	pass_filter.video_render = NULL;
	obs_register_source(&pass_filter);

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
		cmocka_unit_test(plain_source_draws_with_the_default_effect),
		cmocka_unit_test(srgb_aware_source_keeps_the_linear_srgb_flag),
		cmocka_unit_test(custom_draw_source_gets_no_effect),
		cmocka_unit_test(filters_draw_with_the_current_effect),
		cmocka_unit_test(a_source_with_filters_gets_the_current_effect),
		cmocka_unit_test(source_without_data_draws_nothing),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
