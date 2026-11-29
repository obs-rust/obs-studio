/* Characterize obs_source_render_async_video() and its steps,
 * rotate_async_video() and obs_source_draw_texture() (#5941), through the
 * real libobs (hybrid and the C reference).
 *
 * source_render_video() runs it for an async source after
 * obs_source_update_async_video() uploaded the frame. It draws only when
 * the first texture is set, async_active is true and async_textures_stale
 * is false. It draws with the default effect, in the technique and with the
 * multiplier the source draw plan picks for the frame's colour space and
 * the current one; with linear sRGB on, a frame whose alpha is not linear
 * (no OBS_SOURCE_FRAME_LINEAR_ALPHA) is drawn with DrawNonlinearAlpha and
 * the ONE / INVSRCALPHA blend. A rotation turns the frame about -z and
 * moves it back into its box (rotate_async_video()). obs_source_draw_texture()
 * draws the texrender's texture when the source converts on the GPU, else
 * the first texture, as a sprite of its own size, upside down when the
 * frame is flipped, with the framebuffer sRGB flag set to linear sRGB.
 * Afterwards linear sRGB and the framebuffer sRGB flag are what they were.
 *
 * The cases drive the video thread one tick at a time, as
 * test_source_async_update_video does: a tick callback outputs a frame
 * (step 0); the source's own tick takes it and sizes its textures. In the
 * next tick (step 1) the callback sets the case's fields and renders the
 * source into a texture, on the video thread, and keeps the pixels. The
 * source is in no scene, so nothing else renders it.
 *
 * The frame is W x H in four quadrants of opaque red, green, blue and
 * white, so a missing flip, a mirror or a wrong turn shows; colours are 0
 * or 255 so the sRGB transfer leaves them alone. The half-alpha cases draw
 * white at alpha 128 over transparent black, where the two blends give
 * different reds.
 *
 * Left to the Rust swap's Tier 3 call-sequence parity, not observable here:
 * the profiler bracket, the order of the lookups and of the pushes and
 * pops, and the multiplier (1 for an sRGB frame into an sRGB texture).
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

#define SOURCE_ID "test_source_async_render_video_source"

#define CANVAS 16
#define CANVAS_FPS 30
#define W 4
#define H 4
#define SEC 1000000000ULL
#define T (1000ULL * SEC)
/* How long a case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)
/* How far a half-alpha channel may be from the expected value. */
#define TOLERANCE 3

static bool obs_up;

enum pattern {
	/* the four opaque quadrants */
	PATTERN_QUADRANTS,
	/* white at alpha 128 */
	PATTERN_HALF_ALPHA,
};

/* What step 0 outputs and step 1 does before it renders. */
struct setup {
	enum video_format format;
	enum pattern pattern;
	bool flip;
	bool linear_alpha;
	long rotation;
	/* async_active false before the render */
	bool inactive;
	/* linear sRGB on while the source renders */
	bool linear_srgb;
};

/* What the render left. */
struct snap {
	uint8_t px[CANVAS * CANVAS * 4];
	bool rendered;
	bool has_texrender;
	bool linear_srgb_after;
	bool fb_srgb_before;
	bool fb_srgb_after;
};

struct fixture;
typedef void (*step_fn)(struct fixture *f, int step);

struct fixture {
	obs_source_t *source;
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
	return "async render video";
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
	f->source = obs_source_create(SOURCE_ID, "async render video source", NULL, NULL);
	assert_non_null(f->source);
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

/* The quadrant of texel (u, v): 0 top left, 1 top right, 2 bottom left,
 * 3 bottom right. */
static int quadrant(int u, int v)
{
	return (u < W / 2 ? 0 : 1) + (v < H / 2 ? 0 : 2);
}

/* The quadrants' colours, as RGBA. */
static const uint8_t colours[4][4] = {
	{255, 0, 0, 255},
	{0, 255, 0, 255},
	{0, 0, 255, 255},
	{255, 255, 255, 255},
};

/* Queues one frame at `ts` (cache_video() copies it into the cache). */
static void output(struct fixture *f, uint64_t ts)
{
	const struct setup *c = &f->setup;
	static uint8_t bgra[W * H * 4];
	static uint8_t luma[W * H];
	static uint8_t chroma[W * H / 2];
	struct obs_source_frame frame = {
		.width = W,
		.height = H,
		.format = c->format,
		.full_range = true,
		.timestamp = ts,
		.flip = c->flip,
		.flags = c->linear_alpha ? OBS_SOURCE_FRAME_LINEAR_ALPHA : 0,
	};

	if (c->format == VIDEO_FORMAT_NV12) {
		/* full-range white */
		memset(luma, 255, sizeof(luma));
		memset(chroma, 128, sizeof(chroma));
		frame.data[0] = luma;
		frame.data[1] = chroma;
		frame.linesize[0] = W;
		frame.linesize[1] = W;
		video_format_get_parameters_for_format(VIDEO_CS_709, VIDEO_RANGE_FULL, VIDEO_FORMAT_NV12,
						       frame.color_matrix, frame.color_range_min,
						       frame.color_range_max);
	} else {
		for (int v = 0; v < H; v++) {
			for (int u = 0; u < W; u++) {
				uint8_t *p = bgra + (v * W + u) * 4;
				if (c->pattern == PATTERN_HALF_ALPHA) {
					p[0] = p[1] = p[2] = 255;
					p[3] = 128;
				} else {
					const uint8_t *rgba = colours[quadrant(u, v)];
					p[0] = rgba[2];
					p[1] = rgba[1];
					p[2] = rgba[0];
					p[3] = rgba[3];
				}
			}
		}
		frame.data[0] = bgra;
		frame.linesize[0] = W * 4;
	}
	obs_source_output_video(f->source, &frame);
}

/* Renders the source into a CANVAS texture on the calling thread (the
 * video thread) and keeps the pixels, as RGBA. */
static void render(obs_source_t *source, const struct setup *c, struct snap *out)
{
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
		const bool previous = gs_set_linear_srgb(c->linear_srgb);
		out->fb_srgb_before = gs_framebuffer_srgb_enabled();
		obs_source_video_render(source);
		out->linear_srgb_after = gs_get_linear_srgb();
		out->fb_srgb_after = gs_framebuffer_srgb_enabled();
		gs_set_linear_srgb(previous);
		gs_blend_state_pop();
		gs_texrender_end(tr);

		gs_stage_texture(stage, gs_texrender_get_texture(tr));
		if (gs_stagesurface_map(stage, &data, &linesize)) {
			for (int y = 0; y < CANVAS; y++)
				memcpy(out->px + (size_t)y * CANVAS * 4, data + (size_t)y * linesize, CANVAS * 4);
			gs_stagesurface_unmap(stage);
			out->rendered = true;
		}
	}

	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(tr);
	obs_leave_graphics();
}

static void run_case(struct fixture *f, int step)
{
	obs_source_t *s = f->source;
	const struct setup *c = &f->setup;

	if (step == 0) {
		output(f, T + 1);
		return;
	}

	/* step 1: the source's tick took the frame and sized the textures */
	if (c->rotation)
		obs_source_set_async_rotation(s, c->rotation);
	if (c->inactive)
		os_atomic_set_bool(&s->async_active, false);

	render(s, c, &f->snap);
	f->snap.has_texrender = s->async_texrender != NULL;
}

static const struct snap *render_case(struct fixture *f, struct setup setup)
{
	f->setup = setup;
	/* a tick first, so the source ticked at least once */
	drive(f, idle, 2);
	drive(f, run_case, 2);
	assert_true(f->snap.rendered);
	return &f->snap;
}

static const uint8_t *pixel(const struct snap *s, int x, int y)
{
	return s->px + ((size_t)y * CANVAS + (size_t)x) * 4;
}

/* Every pixel in the box at the top left shows the quadrant `texel` maps
 * it to, everything outside is transparent. */
static void expect_quadrants(const struct snap *s, void (*texel)(int x, int y, int *u, int *v))
{
	for (int y = 0; y < CANVAS; y++) {
		for (int x = 0; x < CANVAS; x++) {
			const uint8_t *p = pixel(s, x, y);
			if (x >= W || y >= H) {
				assert_int_equal(p[3], 0);
				continue;
			}
			int u, v;
			texel(x, y, &u, &v);
			const uint8_t *want = colours[quadrant(u, v)];
			for (int i = 0; i < 4; i++) {
				if (p[i] != want[i]) {
					fail_msg("pixel (%d, %d) channel %d: %d, want %d", x, y, i, p[i], want[i]);
				}
			}
		}
	}
}

static void expect_nothing_drawn(const struct snap *s)
{
	for (size_t i = 0; i < sizeof(s->px); i++)
		assert_int_equal(s->px[i], 0);
}

static void expect_restored(const struct snap *s, const struct setup *c)
{
	assert_int_equal(s->linear_srgb_after, c->linear_srgb);
	assert_int_equal(s->fb_srgb_after, s->fb_srgb_before);
}

static void same(int x, int y, int *u, int *v)
{
	*u = x;
	*v = y;
}

static void flipped(int x, int y, int *u, int *v)
{
	*u = x;
	*v = H - 1 - y;
}

/* rotate_async_video() turns the frame about -z and moves it back into
 * the box (the box is square here). */
static void turned_90(int x, int y, int *u, int *v)
{
	*u = W - 1 - y;
	*v = x;
}

static void turned_180(int x, int y, int *u, int *v)
{
	*u = W - 1 - x;
	*v = H - 1 - y;
}

static void turned_270(int x, int y, int *u, int *v)
{
	*u = y;
	*v = H - 1 - x;
}

/* ------------------------------------------------------------------------ */

/* A BGRA frame: the first texture, drawn as it is. */
static void frame_is_drawn(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA};
	const struct snap *s = render_case(f, c);

	assert_false(s->has_texrender);
	expect_quadrants(s, same);
	expect_restored(s, &c);
}

/* A flipped frame: GS_FLIP_V, upside down in the same box. */
static void flipped_frame_is_drawn_upside_down(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .flip = true};
	const struct snap *s = render_case(f, c);

	expect_quadrants(s, flipped);
	expect_restored(s, &c);
}

/* A rotation turns the frame and moves it back into the box. */
static void rotated_90(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .rotation = 90};
	expect_quadrants(render_case(f, c), turned_90);
}

static void rotated_180(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .rotation = 180};
	expect_quadrants(render_case(f, c), turned_180);
}

static void rotated_270(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .rotation = 270};
	expect_quadrants(render_case(f, c), turned_270);
}

/* Rotated and flipped: the flip is the sprite's, so it comes first. */
static void rotated_180_and_flipped(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .rotation = 180, .flip = true};
	/* upside down, then turned half way: mirrored left to right */
	const struct snap *s = render_case(f, c);
	for (int y = 0; y < H; y++) {
		for (int x = 0; x < W; x++) {
			const uint8_t *want = colours[quadrant(W - 1 - x, y)];
			assert_memory_equal(pixel(s, x, y), want, 4);
		}
	}
}

/* async_active false: nothing is drawn. */
static void inactive_source_draws_nothing(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .inactive = true};
	const struct snap *s = render_case(f, c);

	expect_nothing_drawn(s);
	expect_restored(s, &c);
}

/* An NV12 frame converts on the GPU: the texrender's texture is drawn. */
static void gpu_converted_frame_draws_the_texrender(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_NV12};
	const struct snap *s = render_case(f, c);

	assert_true(s->has_texrender);
	for (int y = 0; y < CANVAS; y++) {
		for (int x = 0; x < CANVAS; x++) {
			const uint8_t *p = pixel(s, x, y);
			if (x >= W || y >= H) {
				assert_int_equal(p[3], 0);
				continue;
			}
			for (int i = 0; i < 4; i++) {
				if (p[i] < 255 - TOLERANCE)
					fail_msg("pixel (%d, %d) channel %d: %d, want white", x, y, i, p[i]);
			}
		}
	}
	expect_restored(s, &c);
}

/* With linear sRGB on, the framebuffer sRGB flag is on while the frame
 * draws; the opaque colours come out the same. */
static void linear_srgb_draws_the_same_opaque_frame(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .linear_srgb = true};
	const struct snap *s = render_case(f, c);

	expect_quadrants(s, same);
	expect_restored(s, &c);
}

/* The red of the half-alpha frame's top left pixel; every pixel in the box
 * is the same. */
static int half_alpha_red(const struct snap *s)
{
	const int red = pixel(s, 0, 0)[0];
	for (int y = 0; y < H; y++) {
		for (int x = 0; x < W; x++) {
			const uint8_t *p = pixel(s, x, y);
			assert_int_equal(p[0], red);
			assert_int_equal(p[1], red);
			assert_int_equal(p[2], red);
		}
	}
	assert_int_equal(pixel(s, W, 0)[3], 0);
	return red;
}

static void expect_near(int value, int want)
{
	if (value < want - TOLERANCE || value > want + TOLERANCE)
		fail_msg("%d, want %d", value, want);
}

/* Linear sRGB on and no linear alpha: DrawNonlinearAlpha with ONE /
 * INVSRCALPHA, so the half-alpha white is premultiplied in sRGB, not in
 * linear light: a darker red than the linear-alpha frame's. */
static void nonlinear_alpha_premultiplies_in_srgb(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {
		.format = VIDEO_FORMAT_BGRA,
		.pattern = PATTERN_HALF_ALPHA,
		.linear_srgb = true,
	};
	const struct snap *s = render_case(f, c);

	expect_near(half_alpha_red(s), 128);
	expect_restored(s, &c);
}

/* The same frame with OBS_SOURCE_FRAME_LINEAR_ALPHA: Draw with the
 * caller's blend, alpha applied in linear light. */
static void linear_alpha_blends_in_linear_light(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {
		.format = VIDEO_FORMAT_BGRA,
		.pattern = PATTERN_HALF_ALPHA,
		.linear_srgb = true,
		.linear_alpha = true,
	};
	const struct snap *s = render_case(f, c);

	expect_near(half_alpha_red(s), 188);
	expect_restored(s, &c);
}

/* Linear sRGB off: an sRGB frame into an sRGB target is never non-linear
 * alpha; with or without the flag it blends as drawn. */
static void without_linear_srgb_alpha_is_not_nonlinear(void **state)
{
	struct fixture *f = *state;
	const struct setup c = {.format = VIDEO_FORMAT_BGRA, .pattern = PATTERN_HALF_ALPHA};
	const struct snap *s = render_case(f, c);

	expect_near(half_alpha_red(s), 128);
	expect_restored(s, &c);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(frame_is_drawn, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(flipped_frame_is_drawn_upside_down, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(rotated_90, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(rotated_180, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(rotated_270, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(rotated_180_and_flipped, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(inactive_source_draws_nothing, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(gpu_converted_frame_draws_the_texrender, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(linear_srgb_draws_the_same_opaque_frame, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(nonlinear_alpha_premultiplies_in_srgb, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(linear_alpha_blends_in_linear_light, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(without_linear_srgb_alpha_is_not_nonlinear, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
