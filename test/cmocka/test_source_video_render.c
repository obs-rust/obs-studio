/* Characterize obs_source_video_render() and its steps,
 * source_render_video() and source_draw_route() (#5962), through the real
 * libobs (hybrid and the C reference).
 *
 * obs_source_video_render() draws a source between a reference taken with
 * obs_source_get_ref() and dropped with obs_source_release(); a NULL source
 * logs one LOG_DEBUG line and a source being destroyed (no reference to
 * take) draws nothing. source_render_video() draws nothing for a source
 * without OBS_SOURCE_VIDEO or a disabled one (a disabled filter skips to
 * what is below it); it updates an async input's frame first; then
 * source_draw_route() picks one draw: the filter chain (the first filter
 * drawn with rendering_filter set on its parent), the main render, the
 * filter target, the deinterlacer or the async frame.
 *
 * Each case renders on the test thread inside the graphics context into a
 * small texture and counts what the sources' video_render callbacks saw;
 * the async cases show the source on output channel 0 while frames are
 * pushed, so the graphics thread takes and uploads them as in OBS, and
 * check the drawn pixels.
 *
 * Left to the Rust swap's Tier 1 and Tier 3: the order in which the fields
 * are read, and the debug marker (GS_USE_DEBUG_MARKERS is 0, so it is never
 * drawn). These are characterized, not endorsed. Rendering needs a display,
 * so the cases run (under xvfb-run) on Linux and skip without one. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <graphics/vec4.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

#define PLAIN_ID "video_render_plain"
#define AUDIO_ONLY_ID "video_render_audio_only"
#define NO_RENDER_ID "video_render_no_render"
#define SKIP_FILTER_ID "video_render_skip_filter"
#define PASS_FILTER_ID "video_render_pass_filter"
#define ASYNC_ID "video_render_async"
#define FRAME_SIZE 16
#define CANVAS_SIZE 64
#define PUSH_LIMIT_NS 5000000000ULL
#define MAX_DRAWS 8

static bool obs_up;

/* ------------------------------------------------------------------------- */
/* the log */

static struct {
	int count;
	int level;
	char last[256];
} captured;

static void capture_log(int level, const char *format, va_list args, void *param)
{
	(void)param;
	captured.count++;
	captured.level = level;
	vsnprintf(captured.last, sizeof(captured.last), format, args);
}

/* ------------------------------------------------------------------------- */
/* what the callbacks saw */

struct draw {
	/* 'P' a plain source, 'F' a filter */
	char who;
	/* the source's own reference count while it drew */
	long refs;
	/* its filter parent's rendering_filter, false without a parent */
	bool parent_rendering_filter;
	/* its own rendering_filter */
	bool rendering_filter;
};

static struct {
	int count;
	struct draw draw[MAX_DRAWS];
} drawn;

static void record(char who, obs_source_t *source)
{
	if (drawn.count >= MAX_DRAWS)
		return;
	struct draw *d = &drawn.draw[drawn.count++];
	d->who = who;
	d->refs = os_atomic_load_long(&source->context.control->ref.refs);
	d->parent_rendering_filter = source->filter_parent && source->filter_parent->rendering_filter;
	d->rendering_filter = source->rendering_filter;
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
	return "video render";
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
	return FRAME_SIZE;
}

/* A plain source and the audio-only one draw nothing, and record. */
static void plain_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	record('P', data);
}

/* The filter records, then skips itself (draws what is below it). */
static void skip_filter_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	record('F', data);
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

struct pixel_count {
	int green;
	int red;
	int other;
};

/* Renders the source into a CANVAS_SIZE texture on the calling thread,
 * counts its green, red and other drawn (not transparent) pixels, and
 * clears what the callbacks saw first. */
static struct pixel_count render_and_count(obs_source_t *source)
{
	struct pixel_count count = {0, 0, 0};
	uint8_t *data;
	uint32_t linesize;

	memset(&drawn, 0, sizeof(drawn));
	obs_enter_graphics();
	gs_texrender_t *tr = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(CANVAS_SIZE, CANVAS_SIZE, GS_RGBA);

	if (gs_texrender_begin(tr, CANVAS_SIZE, CANVAS_SIZE)) {
		struct vec4 clear;
		vec4_zero(&clear);
		gs_clear(GS_CLEAR_COLOR, &clear, 0.0f, 0);
		gs_ortho(0.0f, (float)CANVAS_SIZE, 0.0f, (float)CANVAS_SIZE, -100.0f, 100.0f);
		gs_blend_state_push();
		gs_reset_blend_state();
		obs_source_video_render(source);
		gs_blend_state_pop();
		gs_texrender_end(tr);

		gs_stage_texture(stage, gs_texrender_get_texture(tr));
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			for (int y = 0; y < CANVAS_SIZE; y++) {
				const uint8_t *row = data + (size_t)y * linesize;
				for (int x = 0; x < CANVAS_SIZE; x++) {
					const uint8_t *p = row + x * 4;
					if (p[0] == 0 && p[1] == 255 && p[2] == 0 && p[3] == 255)
						count.green++;
					else if (p[0] == 255 && p[1] == 0 && p[2] == 0 && p[3] == 255)
						count.red++;
					else if (p[3] != 0)
						count.other++;
				}
			}
			gs_stagesurface_unmap(stage);
		}
	}

	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
	return count;
}

static obs_source_t *create(const char *id)
{
	obs_source_t *source = obs_source_create_private(id, id, NULL);
	assert_non_null(source);
	return source;
}

/* ------------------------------------------------------------------------- */
/* the reference bracket */

/* A NULL source: one LOG_DEBUG line naming the function and the parameter,
 * nothing drawn. */
static void null_source_logs_and_returns(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	log_handler_t old_handler;
	void *old_param;
	base_get_log_handler(&old_handler, &old_param);
	memset(&captured, 0, sizeof(captured));
	base_set_log_handler(capture_log, NULL);
	obs_source_video_render(NULL);
	base_set_log_handler(old_handler, old_param);

	assert_int_equal(captured.count, 1);
	assert_int_equal(captured.level, LOG_DEBUG);
	assert_string_equal(captured.last, "obs_source_video_render: Null 'source' parameter");
}

/* A plain source draws once, through its main render, holding one more
 * reference while it draws; afterwards the count is back. */
static void main_render_draws_inside_a_reference(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(PLAIN_ID);
	const long before = refs_of(source);
	render_and_count(source);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_int_equal(drawn.draw[0].refs, before + 1);
	assert_false(drawn.draw[0].rendering_filter);
	assert_int_equal(refs_of(source), before);
	obs_source_release(source);
	settle();
}

/* A source being destroyed (its reference count at -1, so
 * obs_source_get_ref() gives nothing) draws nothing and is left as it was. */
static void destroyed_source_draws_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(PLAIN_ID);
	const long before = refs_of(source);
	os_atomic_set_long(&source->context.control->ref.refs, -1);
	render_and_count(source);
	const long during = refs_of(source);
	os_atomic_set_long(&source->context.control->ref.refs, before);
	assert_int_equal(drawn.count, 0);
	assert_int_equal(during, -1);
	obs_source_release(source);
	settle();
}

/* ------------------------------------------------------------------------- */
/* nothing to draw */

/* Without OBS_SOURCE_VIDEO, video_render is never called. */
static void source_without_video_draws_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(AUDIO_ONLY_ID);
	struct pixel_count count = render_and_count(source);
	assert_int_equal(drawn.count, 0);
	assert_int_equal(count.green + count.red + count.other, 0);
	obs_source_release(source);
	settle();
}

/* A disabled source draws nothing; enabled again, it draws. */
static void disabled_source_draws_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(PLAIN_ID);
	obs_source_set_enabled(source, false);
	render_and_count(source);
	assert_int_equal(drawn.count, 0);
	obs_source_set_enabled(source, true);
	render_and_count(source);
	assert_int_equal(drawn.count, 1);
	obs_source_release(source);
	settle();
}

/* OBS_SOURCE_VIDEO without video_render, no filter target, no
 * deinterlacing: the async draw, which has no frame to draw. */
static void video_without_render_draws_nothing(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *source = create(NO_RENDER_ID);
	struct pixel_count count = render_and_count(source);
	assert_int_equal(drawn.count, 0);
	assert_int_equal(count.green + count.red + count.other, 0);
	obs_source_release(source);
	settle();
}

/* ------------------------------------------------------------------------- */
/* filters */

/* With a filter the chain draws: the filter first, with rendering_filter
 * set on its parent, then (the filter skips itself) the parent; afterwards
 * rendering_filter is clear again and every reference is back. */
static void filter_chain_draws_the_filter_then_the_parent(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *filter = create(SKIP_FILTER_ID);
	obs_source_filter_add(parent, filter);
	const long parent_refs = refs_of(parent);
	const long filter_refs = refs_of(filter);

	render_and_count(parent);
	assert_int_equal(drawn.count, 2);
	assert_int_equal(drawn.draw[0].who, 'F');
	assert_true(drawn.draw[0].parent_rendering_filter);
	/* the filter holds the chain's reference and its own render's */
	assert_int_equal(drawn.draw[0].refs, filter_refs + 2);
	assert_int_equal(drawn.draw[1].who, 'P');
	assert_true(drawn.draw[1].rendering_filter);
	assert_false(parent->rendering_filter);
	assert_int_equal(refs_of(parent), parent_refs);
	assert_int_equal(refs_of(filter), filter_refs);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
}

/* A disabled filter is skipped: the parent draws, the filter's render is
 * never called. */
static void disabled_filter_skips_to_the_parent(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *filter = create(SKIP_FILTER_ID);
	obs_source_filter_add(parent, filter);
	obs_source_set_enabled(filter, false);

	render_and_count(parent);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_true(drawn.draw[0].rendering_filter);
	assert_false(parent->rendering_filter);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
}

/* A filter without video_render draws its target: here the parent, which,
 * with rendering_filter set, draws its own main render. */
static void filter_without_render_draws_its_target(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *filter = create(PASS_FILTER_ID);
	obs_source_filter_add(parent, filter);
	const long parent_refs = refs_of(parent);

	render_and_count(parent);
	assert_int_equal(drawn.count, 1);
	assert_int_equal(drawn.draw[0].who, 'P');
	assert_true(drawn.draw[0].rendering_filter);
	/* the outer render's reference and the target render's */
	assert_int_equal(drawn.draw[0].refs, parent_refs + 2);
	assert_false(parent->rendering_filter);
	assert_int_equal(refs_of(parent), parent_refs);

	obs_source_filter_remove(parent, filter);
	obs_source_release(filter);
	obs_source_release(parent);
	settle();
}

/* Two filters: the top one passes to the one below it, which skips to the
 * parent. */
static void filters_draw_down_the_chain(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	obs_source_t *parent = create(PLAIN_ID);
	obs_source_t *below = create(SKIP_FILTER_ID);
	obs_source_t *top = create(PASS_FILTER_ID);
	obs_source_filter_add(parent, below);
	obs_source_filter_add(parent, top);

	render_and_count(parent);
	assert_int_equal(drawn.count, 2);
	assert_int_equal(drawn.draw[0].who, 'F');
	assert_int_equal(drawn.draw[1].who, 'P');

	obs_source_filter_remove(parent, top);
	obs_source_filter_remove(parent, below);
	obs_source_release(top);
	obs_source_release(below);
	obs_source_release(parent);
	settle();
}

/* ------------------------------------------------------------------------- */
/* async */

/* An async source shown on channel 0 while frames of green even rows and
 * red odd rows are pushed until it has a size; then rendered on this
 * thread. */
static struct pixel_count render_async(enum obs_deinterlace_mode mode)
{
	static uint8_t pixels[FRAME_SIZE * FRAME_SIZE * 4];
	for (size_t i = 0; i < FRAME_SIZE * FRAME_SIZE; i++) {
		const bool odd = (i / FRAME_SIZE) % 2 == 1;
		pixels[i * 4 + 0] = odd ? 255 : 0;
		pixels[i * 4 + 1] = odd ? 0 : 255;
		pixels[i * 4 + 2] = 0;
		pixels[i * 4 + 3] = 255;
	}

	obs_source_t *source = create(ASYNC_ID);
	obs_source_set_deinterlace_mode(source, mode);

	obs_set_output_source(0, source);
	const uint64_t start = os_gettime_ns();
	for (uint64_t n = 0;; n++) {
		const uint64_t ts = start + n * 33333333ULL;
		if (ts - start > PUSH_LIMIT_NS)
			break;
		struct obs_source_frame frame = {
			.data = {pixels},
			.linesize = {FRAME_SIZE * 4},
			.width = FRAME_SIZE,
			.height = FRAME_SIZE,
			.format = VIDEO_FORMAT_RGBA,
			.full_range = true,
			.timestamp = ts,
		};
		os_sleepto_ns(ts);
		obs_source_output_video(source, &frame);
		/* a few frames past the first size, so the deinterlacer has
		 * its previous frame too */
		if (n > 10 && obs_source_get_width(source) == FRAME_SIZE)
			break;
	}

	struct pixel_count count = render_and_count(source);

	obs_set_output_source(0, NULL);
	obs_source_output_video(source, NULL);
	obs_source_release(source);
	settle();
	return count;
}

/* An async input draws its current frame. */
static void async_source_draws_its_frame(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct pixel_count count = render_async(OBS_DEINTERLACE_MODE_DISABLE);
	fprintf(stderr, "async: %d green, %d red, %d other\n", count.green, count.red, count.other);
	assert_int_equal(count.green, FRAME_SIZE * FRAME_SIZE / 2);
	assert_int_equal(count.red, FRAME_SIZE * FRAME_SIZE / 2);
	assert_int_equal(count.other, 0);
}

/* With deinterlacing on it draws through the deinterlacer: Discard keeps
 * one field and doubles its lines, so every row shows the odd (red) rows. */
static void deinterlaced_source_draws_one_field(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct pixel_count count = render_async(OBS_DEINTERLACE_MODE_DISCARD);
	fprintf(stderr, "deinterlaced: %d green, %d red, %d other\n", count.green, count.red, count.other);
	assert_int_equal(count.green, 0);
	assert_int_equal(count.red, FRAME_SIZE * FRAME_SIZE);
	assert_int_equal(count.other, 0);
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

	struct obs_source_info audio_only = plain;
	audio_only.id = AUDIO_ONLY_ID;
	audio_only.output_flags = OBS_SOURCE_AUDIO;
	obs_register_source(&audio_only);

	struct obs_source_info no_render = plain;
	no_render.id = NO_RENDER_ID;
	no_render.video_render = NULL;
	obs_register_source(&no_render);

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

	struct obs_source_info async = {
		.id = ASYNC_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = any_name,
		.create = keep_source,
		.destroy = no_destroy,
	};
	obs_register_source(&async);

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
		cmocka_unit_test(null_source_logs_and_returns),
		cmocka_unit_test(main_render_draws_inside_a_reference),
		cmocka_unit_test(destroyed_source_draws_nothing),
		cmocka_unit_test(source_without_video_draws_nothing),
		cmocka_unit_test(disabled_source_draws_nothing),
		cmocka_unit_test(video_without_render_draws_nothing),
		cmocka_unit_test(filter_chain_draws_the_filter_then_the_parent),
		cmocka_unit_test(disabled_filter_skips_to_the_parent),
		cmocka_unit_test(filter_without_render_draws_its_target),
		cmocka_unit_test(filters_draw_down_the_chain),
		cmocka_unit_test(async_source_draws_its_frame),
		cmocka_unit_test(deinterlaced_source_draws_one_field),
	};

	return cmocka_run_group_tests(tests, setup, teardown);
}
