/* Characterize obs_source_update_async_video() and its steps,
 * check_to_swap_bgrx_bgra() and recreate_async_texture() (#5938), through
 * the real libobs (hybrid and the C reference).
 *
 * source_render_video() runs obs_source_update_async_video() once per
 * render for an async source, before it draws. Only when async_rendered is
 * false (obs_source_video_tick() clears it every tick) it sets it, takes
 * cur_async_frame with obs_source_get_frame(), and with a frame: recreates
 * the first texture when a BGRX texture meets a BGRA frame or the other way
 * round (obs_source_async_upload_bgr_swap()); unless the source is decoupled
 * and unbuffered, re-anchors the timing under audio_buf_mutex
 * (timing_adjust = the frame time - the frame's timestamp, timing_set);
 * when async_update_texture is set, uploads the frame with
 * update_async_textures() and clears async_update_texture and
 * async_textures_stale; stores async_last_rendered_ts and gives the frame
 * back with obs_source_release_frame().
 *
 * The cases drive the video thread one tick at a time, as
 * test_source_async_tick_entry does: a tick callback, which libobs runs
 * before it ticks the sources, outputs a frame (step 0); the source's own
 * tick then takes it as cur_async_frame and sizes its textures. In the next
 * tick (step 1) the callback sets the case's fields and renders the source
 * into a texture, on the video thread, and records what the render left.
 * The source is in no scene, so nothing else renders it.
 *
 * These are characterized, not endorsed. Rendering needs core video, so the
 * cases run (under xvfb-run) on Linux and skip without a display. */

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs-internal.h>
#include <util/platform.h>
#include <util/threading.h>

#define SOURCE_ID "test_source_async_update_video_source"

#define CANVAS 64
#define CANVAS_FPS 30
#define W 4
#define H 4
#define SEC 1000000000ULL
/* A source clock far from 0 and from the canvas clock. */
#define T (1000ULL * SEC)
/* timing_adjust before the render, so a re-anchor shows. */
#define STALE_ADJUST 12345ULL
/* async_last_rendered_ts before the render. */
#define STALE_LAST_TS 777ULL
/* How long a case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)

static bool obs_up;

/* What step 1 does before it renders. */
struct setup {
	/* async_rendered before the render (already rendered this tick) */
	bool rendered;
	/* take cur_async_frame away first: nothing to show */
	bool no_frame;
	bool update_texture;
	bool decoupled;
	bool unbuffered;
	/* when not VIDEO_FORMAT_NONE, cur_async_frame's format before the
	 * render (the texture keeps the format it was sized with) */
	enum video_format frame_format;
	/* render twice in the same tick */
	bool twice;
};

/* What the render left. */
struct snap {
	struct obs_source_frame *frame;
	struct obs_source_frame *cur_after;
	long refs_after;
	bool cache_used_after;
	bool rendered_after;
	bool update_texture_after;
	bool stale_after;
	bool timing_set_after;
	uint64_t timing_adjust_after;
	uint64_t last_rendered_ts_after;
	uint64_t frame_time;
	gs_texture_t *tex_before;
	gs_texture_t *tex_after;
	enum gs_color_format tex_format_before;
	enum gs_color_format tex_format_after;
	uint32_t tex_cx_after;
	uint32_t tex_cy_after;
	/* pixels the first and the second render drew */
	int drawn;
	int drawn_again;
};

struct fixture;
typedef void (*step_fn)(struct fixture *f, int step);

struct fixture {
	obs_source_t *source;
	enum video_format output_format;
	struct setup setup;
	struct snap snap;

	/* the tick driver: run(f, step) on the video thread, steps times */
	step_fn run;
	int steps;
	int step;
	bool done;
};

static pthread_mutex_t drive_mutex;
static struct fixture *driven;

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "async update video";
}

static void source_destroy(void *data)
{
	UNUSED_PARAMETER(data);
}

static void *source_create(obs_data_t *settings, obs_source_t *source)
{
	UNUSED_PARAMETER(settings);
	return source;
}

static void tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);

	pthread_mutex_lock(&drive_mutex);
	struct fixture *f = driven;
	if (f && !f->done) {
		f->run(f, f->step);
		f->step++;
		f->done = f->step >= f->steps;
	}
	pthread_mutex_unlock(&drive_mutex);
}

static void quiet_log(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(format);
	UNUSED_PARAMETER(args);
	UNUSED_PARAMETER(param);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);

	pthread_mutex_init(&drive_mutex, NULL);
	base_set_log_handler(quiet_log, NULL);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed (no display?)\n");
		return 0;
	}
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = CANVAS_FPS,
		.fps_den = 1,
		.base_width = CANVAS,
		.base_height = CANVAS,
		.output_width = CANVAS,
		.output_height = CANVAS,
		.output_format = VIDEO_FORMAT_BGRA,
		.colorspace = VIDEO_CS_SRGB,
		.range = VIDEO_RANGE_FULL,
		.scale_type = OBS_SCALE_POINT,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}

	struct obs_source_info source = {
		.id = SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_ASYNC_VIDEO,
		.get_name = source_name,
		.create = source_create,
		.destroy = source_destroy,
	};
	obs_register_source(&source);
	obs_add_tick_callback(tick, NULL);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up) {
		obs_remove_tick_callback(tick, NULL);
		obs_shutdown();
	}
	pthread_mutex_destroy(&drive_mutex);
	return 0;
}

/* ------------------------------------------------------------------------ */

static int case_setup(void **state)
{
	if (!obs_up) {
		skip();
		return 0;
	}
	struct fixture *f = calloc(1, sizeof(*f));
	assert_non_null(f);
	f->source = obs_source_create(SOURCE_ID, "async update video source", NULL, NULL);
	assert_non_null(f->source);
	f->output_format = VIDEO_FORMAT_BGRA;
	*state = f;
	return 0;
}

/* Runs `run` on the video thread for `steps` ticks in a row. */
static void drive(struct fixture *f, step_fn run, int steps)
{
	pthread_mutex_lock(&drive_mutex);
	f->run = run;
	f->steps = steps;
	f->step = 0;
	f->done = false;
	driven = f;
	pthread_mutex_unlock(&drive_mutex);

	const uint64_t begin = os_gettime_ns();
	bool done = false;
	while (!done && os_gettime_ns() - begin < WAIT_LIMIT_NS) {
		os_sleep_ms(5);
		pthread_mutex_lock(&drive_mutex);
		done = f->done;
		pthread_mutex_unlock(&drive_mutex);
	}
	pthread_mutex_lock(&drive_mutex);
	driven = NULL;
	pthread_mutex_unlock(&drive_mutex);
	assert_true(done);
}

static void idle(struct fixture *f, int step)
{
	UNUSED_PARAMETER(f);
	UNUSED_PARAMETER(step);
}

static int case_teardown(void **state)
{
	struct fixture *f = *state;

	if (!f)
		return 0;
	obs_source_output_video(f->source, NULL);
	/* the frames the source held go with the next ticks */
	drive(f, idle, 3);
	obs_source_remove(f->source);
	obs_source_release(f->source);
	free(f);
	return 0;
}

static const uint8_t *pixels(void)
{
	static uint8_t px[W * H * 4];
	memset(px, 0x80, sizeof(px));
	return px;
}

/* Queues one frame at `ts` (cache_video() copies it into the cache). */
static void output(struct fixture *f, uint64_t ts)
{
	struct obs_source_frame frame = {
		.data = {(uint8_t *)pixels()},
		.linesize = {W * 4},
		.width = W,
		.height = H,
		.format = f->output_format,
		.full_range = true,
		.timestamp = ts,
	};
	obs_source_output_video(f->source, &frame);
}

/* Renders the source into a CANVAS texture on the calling thread (the
 * video thread) and counts the drawn (not transparent) pixels. */
static int render_and_count(obs_source_t *source)
{
	int drawn = 0;
	uint8_t *data;
	uint32_t linesize;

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
		obs_source_video_render(source);
		gs_blend_state_pop();
		gs_texrender_end(tr);

		gs_stage_texture(stage, gs_texrender_get_texture(tr));
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			for (int y = 0; y < CANVAS; y++) {
				const uint8_t *row = data + (size_t)y * linesize;
				for (int x = 0; x < CANVAS; x++) {
					if (row[x * 4 + 3] != 0)
						drawn++;
				}
			}
			gs_stagesurface_unmap(stage);
		}
	}

	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
	return drawn;
}

static bool cache_used(obs_source_t *s, struct obs_source_frame *frame)
{
	for (size_t i = 0; i < s->async_cache.num; i++) {
		if (s->async_cache.array[i].frame == frame)
			return s->async_cache.array[i].used;
	}
	return false;
}

static void run_case(struct fixture *f, int step)
{
	obs_source_t *s = f->source;
	struct snap *out = &f->snap;
	const struct setup *c = &f->setup;

	if (step == 0) {
		output(f, T + 1);
		return;
	}

	/* step 1: the source's tick took the frame and sized the textures */
	pthread_mutex_lock(&s->async_mutex);
	out->frame = s->cur_async_frame;
	if (c->no_frame && s->cur_async_frame) {
		/* back to the cache, as async_tick() releases a frame */
		for (size_t i = 0; i < s->async_cache.num; i++) {
			if (s->async_cache.array[i].frame == s->cur_async_frame)
				s->async_cache.array[i].used = false;
		}
		s->cur_async_frame = NULL;
	}
	if (s->cur_async_frame && c->frame_format != VIDEO_FORMAT_NONE)
		s->cur_async_frame->format = c->frame_format;
	pthread_mutex_unlock(&s->async_mutex);

	pthread_mutex_lock(&s->audio_buf_mutex);
	s->timing_set = false;
	s->timing_adjust = STALE_ADJUST;
	pthread_mutex_unlock(&s->audio_buf_mutex);

	s->async_rendered = c->rendered;
	s->async_update_texture = c->update_texture;
	s->async_decoupled = c->decoupled;
	s->async_unbuffered = c->unbuffered;
	s->async_last_rendered_ts = STALE_LAST_TS;
	os_atomic_set_bool(&s->async_textures_stale, true);

	out->frame_time = obs_get_video_frame_time();
	out->tex_before = s->async_textures[0];
	obs_enter_graphics();
	out->tex_format_before = gs_texture_get_color_format(s->async_textures[0]);
	obs_leave_graphics();

	out->drawn = render_and_count(s);
	if (c->twice)
		out->drawn_again = render_and_count(s);

	pthread_mutex_lock(&s->async_mutex);
	out->cur_after = s->cur_async_frame;
	out->refs_after = out->frame ? os_atomic_load_long(&out->frame->refs) : 0;
	out->cache_used_after = out->frame ? cache_used(s, out->frame) : false;
	pthread_mutex_unlock(&s->async_mutex);
	out->rendered_after = s->async_rendered;
	out->update_texture_after = s->async_update_texture;
	out->stale_after = os_atomic_load_bool(&s->async_textures_stale);
	pthread_mutex_lock(&s->audio_buf_mutex);
	out->timing_set_after = s->timing_set;
	out->timing_adjust_after = s->timing_adjust;
	pthread_mutex_unlock(&s->audio_buf_mutex);
	out->last_rendered_ts_after = s->async_last_rendered_ts;
	out->tex_after = s->async_textures[0];
	obs_enter_graphics();
	out->tex_format_after = gs_texture_get_color_format(s->async_textures[0]);
	out->tex_cx_after = gs_texture_get_width(s->async_textures[0]);
	out->tex_cy_after = gs_texture_get_height(s->async_textures[0]);
	obs_leave_graphics();

	/* the frame keeps its format for the cache */
	if (out->frame && c->frame_format != VIDEO_FORMAT_NONE)
		out->frame->format = f->output_format;
	/* the next ticks run with the default fields */
	s->async_update_texture = false;
	s->async_decoupled = false;
	s->async_unbuffered = false;
}

static const struct snap *render_case(struct fixture *f, struct setup setup)
{
	f->setup = setup;
	/* a tick first, so the source ticked at least once */
	drive(f, idle, 2);
	drive(f, run_case, 2);
	assert_non_null(f->snap.frame);
	assert_non_null(f->snap.tex_before);
	return &f->snap;
}

/* The frame taken, re-anchored, uploaded and given back. */
static void expect_shown(const struct snap *s)
{
	assert_true(s->rendered_after);
	assert_null(s->cur_after);
	/* obs_source_get_frame() added one, obs_source_release_frame()
	 * dropped it and marked the cache entry unused */
	assert_int_equal(s->refs_after, 1);
	assert_false(s->cache_used_after);
	assert_int_equal(s->last_rendered_ts_after, T + 1);
}

static void expect_reanchored(const struct snap *s)
{
	assert_true(s->timing_set_after);
	assert_int_equal(s->timing_adjust_after, s->frame_time - (T + 1));
}

static void expect_not_reanchored(const struct snap *s)
{
	assert_false(s->timing_set_after);
	assert_int_equal(s->timing_adjust_after, STALE_ADJUST);
}

/* ------------------------------------------------------------------------ */

/* A frame with async_update_texture: uploaded, the flags cleared, the
 * timing re-anchored, the frame drawn. */
static void frame_is_uploaded_and_drawn(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.update_texture = true});

	expect_shown(s);
	expect_reanchored(s);
	assert_false(s->update_texture_after);
	assert_false(s->stale_after);
	assert_ptr_equal(s->tex_after, s->tex_before);
	assert_int_equal(s->tex_format_after, GS_BGRA);
	assert_int_equal(s->drawn, W * H);
}

/* Without async_update_texture nothing is uploaded: the stale flag stays,
 * so nothing is drawn, but the frame is still taken, re-anchored and its
 * timestamp stored. */
static void no_update_keeps_the_stale_texture(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.update_texture = false});

	expect_shown(s);
	expect_reanchored(s);
	assert_false(s->update_texture_after);
	assert_true(s->stale_after);
	assert_int_equal(s->drawn, 0);
}

/* Already rendered this tick: nothing at all happens, and the frame stays
 * the source's current one. */
static void rendered_already_does_nothing(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.rendered = true, .update_texture = true});

	assert_true(s->rendered_after);
	assert_ptr_equal(s->cur_after, s->frame);
	assert_int_equal(s->refs_after, 1);
	assert_true(s->cache_used_after);
	assert_true(s->update_texture_after);
	assert_true(s->stale_after);
	assert_int_equal(s->last_rendered_ts_after, STALE_LAST_TS);
	expect_not_reanchored(s);
	assert_int_equal(s->drawn, 0);
}

/* A second render in the same tick finds async_rendered set: the frame is
 * not taken again, and the uploaded texture is drawn again. */
static void second_render_in_a_tick_only_draws(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.update_texture = true, .twice = true});

	expect_shown(s);
	expect_reanchored(s);
	assert_false(s->stale_after);
	assert_int_equal(s->drawn, W * H);
	assert_int_equal(s->drawn_again, W * H);
}

/* No current frame: only async_rendered is set. */
static void no_frame_sets_only_rendered(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.no_frame = true, .update_texture = true});

	assert_true(s->rendered_after);
	assert_null(s->cur_after);
	assert_int_equal(s->refs_after, 1);
	assert_false(s->cache_used_after);
	assert_true(s->update_texture_after);
	assert_true(s->stale_after);
	assert_int_equal(s->last_rendered_ts_after, STALE_LAST_TS);
	expect_not_reanchored(s);
	assert_int_equal(s->drawn, 0);
}

/* Decoupled and unbuffered: the timing is not re-anchored. */
static void decoupled_unbuffered_keeps_the_timing(void **state)
{
	struct fixture *f = *state;
	const struct snap *s =
		render_case(f, (struct setup){.update_texture = true, .decoupled = true, .unbuffered = true});

	expect_shown(s);
	expect_not_reanchored(s);
	assert_false(s->stale_after);
}

/* Decoupled but buffered, and unbuffered but not decoupled: re-anchored. */
static void decoupled_buffered_reanchors(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.update_texture = true, .decoupled = true});

	expect_shown(s);
	expect_reanchored(s);
}

static void unbuffered_not_decoupled_reanchors(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.update_texture = true, .unbuffered = true});

	expect_shown(s);
	expect_reanchored(s);
}

/* A BGRA texture and a BGRX frame: the texture is recreated as BGRX, the
 * same size, before the upload. */
static void bgrx_frame_swaps_a_bgra_texture(void **state)
{
	struct fixture *f = *state;
	const struct snap *s =
		render_case(f, (struct setup){.update_texture = true, .frame_format = VIDEO_FORMAT_BGRX});

	expect_shown(s);
	assert_int_equal(s->tex_format_before, GS_BGRA);
	assert_int_equal(s->tex_format_after, GS_BGRX);
	assert_int_equal(s->tex_cx_after, W);
	assert_int_equal(s->tex_cy_after, H);
	assert_false(s->stale_after);
	assert_int_equal(s->drawn, W * H);
}

/* A BGRX texture and a BGRA frame: recreated as BGRA. */
static void bgra_frame_swaps_a_bgrx_texture(void **state)
{
	struct fixture *f = *state;
	f->output_format = VIDEO_FORMAT_BGRX;
	const struct snap *s =
		render_case(f, (struct setup){.update_texture = true, .frame_format = VIDEO_FORMAT_BGRA});

	expect_shown(s);
	assert_int_equal(s->tex_format_before, GS_BGRX);
	assert_int_equal(s->tex_format_after, GS_BGRA);
	assert_int_equal(s->tex_cx_after, W);
	assert_int_equal(s->tex_cy_after, H);
}

/* The swap does not depend on the upload: without async_update_texture the
 * texture is still recreated. */
static void swap_without_update(void **state)
{
	struct fixture *f = *state;
	const struct snap *s =
		render_case(f, (struct setup){.update_texture = false, .frame_format = VIDEO_FORMAT_BGRX});

	expect_shown(s);
	assert_int_equal(s->tex_format_after, GS_BGRX);
	assert_true(s->stale_after);
	assert_int_equal(s->drawn, 0);
}

/* Matching formats: the texture stays. */
static void matching_format_keeps_the_texture(void **state)
{
	struct fixture *f = *state;
	f->output_format = VIDEO_FORMAT_BGRX;
	const struct snap *s = render_case(f, (struct setup){.update_texture = true});

	expect_shown(s);
	assert_int_equal(s->tex_format_after, GS_BGRX);
	assert_ptr_equal(s->tex_after, s->tex_before);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(frame_is_uploaded_and_drawn, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(no_update_keeps_the_stale_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(rendered_already_does_nothing, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(second_render_in_a_tick_only_draws, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(no_frame_sets_only_rendered, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(decoupled_unbuffered_keeps_the_timing, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(decoupled_buffered_reanchors, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(unbuffered_not_decoupled_reanchors, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(bgrx_frame_swaps_a_bgra_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(bgra_frame_swaps_a_bgrx_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(swap_without_update, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(matching_format_keeps_the_texture, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
