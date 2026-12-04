/* Characterize update_async_textures() and its steps,
 * update_async_texrender() and upload_raw_frame() (#5948), through the real
 * libobs (hybrid and the C reference).
 *
 * obs_source_update_async_video() runs it once a render for an async
 * source whose tick sized its textures (set_async_texture_size()). It
 * stores the frame's flip in async_flip and OBS_SOURCE_FRAME_LINEAR_ALPHA in
 * async_linear_alpha. A source that converts on the GPU uploads every plane
 * of the frame into its texture (upload_raw_frame()) and draws them into
 * the texrender with the conversion effect, in the technique of the
 * conversion plan, with the size, HDR and colour uniforms and, for a
 * limited range frame, color_range_min and color_range_max. A frame that
 * needs no conversion (full-range BGRA) sets the first texture from plane 0
 * and no texrender is made. obs_source_render_async_video() then draws the
 * texrender's texture, or the first texture.
 *
 * The cases drive the video thread one tick at a time, as
 * test_source_async_render_video does: a tick callback outputs a frame
 * (step 0); the source's own tick takes it and sizes its textures. In the
 * next tick (step 1) the callback renders the source into a texture, on the
 * video thread (the render uploads the frame first), and keeps the pixels
 * and the fields the upload stored. The source is in no scene, so nothing
 * else renders it.
 *
 * The frames are W x H in four quadrants: a checker of white (top left,
 * bottom right) and black, or for the opaque BGRA frames red, green, blue
 * and white. A plane left out of the upload, a plane uploaded into the
 * wrong texture, or a limited range frame drawn without its range shows as
 * a wrong colour.
 *
 * Left to the Rust swap's Tier 3 call-sequence parity, not observable here:
 * the debug marker, the texrender reset, the order of the lookups and the
 * sets, every uniform's value, the blending switched off and back on, and
 * the draw call.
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

#define SOURCE_ID "test_source_async_textures_source"

#define CANVAS 16
#define CANVAS_FPS 30
#define W 4
#define H 4
#define SEC 1000000000ULL
#define T (1000ULL * SEC)
/* How long a case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)
/* How far a converted channel may be from the expected value. */
#define TOLERANCE 4

static bool obs_up;

/* What step 0 outputs. */
struct setup {
	enum video_format format;
	/* a limited range frame (the default is full range) */
	bool limited;
	bool flip;
	bool linear_alpha;
	/* NV12 only: luma 16 and Cr 255, past the limited range's 240 */
	bool out_of_range;
};

/* What the render left. */
struct snap {
	uint8_t px[CANVAS * CANVAS * 4];
	bool rendered;
	bool has_texrender;
	bool gpu_conversion;
	bool flip;
	bool linear_alpha;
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
	return "async textures";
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
	f->source = obs_source_create(SOURCE_ID, "async textures source", NULL, NULL);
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

/* The checker: white in quadrants 0 and 3, black in 1 and 2. */
static bool checker_white(int u, int v)
{
	const int q = quadrant(u, v);
	return q == 0 || q == 3;
}

/* The opaque BGRA frame's quadrants, as RGBA. */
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
	static uint8_t chroma_u[W * H / 4];
	static uint8_t chroma_v[W * H / 4];
	static uint8_t chroma_uv[W * H / 2];
	static uint16_t luma16[W * H];
	static uint16_t chroma16_u[W * H / 4];
	static uint16_t chroma16_v[W * H / 4];
	/* limited range: black 16, white 235 */
	const uint8_t black = c->limited ? 16 : 0;
	const uint8_t white = c->limited ? 235 : 255;
	struct obs_source_frame frame = {
		.width = W,
		.height = H,
		.format = c->format,
		.full_range = !c->limited,
		.timestamp = ts,
		.flip = c->flip,
		.flags = c->linear_alpha ? OBS_SOURCE_FRAME_LINEAR_ALPHA : 0,
		.trc = VIDEO_TRC_SRGB,
	};
	const enum video_range_type range = c->limited ? VIDEO_RANGE_PARTIAL : VIDEO_RANGE_FULL;
	const enum video_colorspace space = c->format == VIDEO_FORMAT_BGRA ? VIDEO_CS_SRGB : VIDEO_CS_709;
	video_format_get_parameters_for_format(space, range, c->format, frame.color_matrix, frame.color_range_min,
					       frame.color_range_max);

	for (int v = 0; v < H; v++) {
		for (int u = 0; u < W; u++)
			luma[v * W + u] = checker_white(u, v) ? white : black;
	}
	switch (c->format) {
	case VIDEO_FORMAT_I420:
		frame.data[0] = luma;
		memset(chroma_u, 128, sizeof(chroma_u));
		memset(chroma_v, 128, sizeof(chroma_v));
		frame.data[1] = chroma_u;
		frame.data[2] = chroma_v;
		frame.linesize[0] = W;
		frame.linesize[1] = W / 2;
		frame.linesize[2] = W / 2;
		break;
	case VIDEO_FORMAT_Y800:
		frame.data[0] = luma;
		frame.linesize[0] = W;
		break;
	case VIDEO_FORMAT_NV12:
		memset(chroma_uv, 128, sizeof(chroma_uv));
		if (c->out_of_range) {
			memset(luma, 16, sizeof(luma));
			for (size_t i = 1; i < sizeof(chroma_uv); i += 2)
				chroma_uv[i] = 255;
		}
		frame.data[0] = luma;
		frame.data[1] = chroma_uv;
		frame.linesize[0] = W;
		frame.linesize[1] = W;
		break;
	case VIDEO_FORMAT_I010:
		for (int i = 0; i < W * H; i++)
			luma16[i] = luma[i] ? 1023 : 0;
		for (int i = 0; i < W * H / 4; i++)
			chroma16_u[i] = chroma16_v[i] = 512;
		frame.data[0] = (uint8_t *)luma16;
		frame.data[1] = (uint8_t *)chroma16_u;
		frame.data[2] = (uint8_t *)chroma16_v;
		frame.linesize[0] = W * 2;
		frame.linesize[1] = W;
		frame.linesize[2] = W;
		break;
	default:
		/* BGRA: the opaque quadrants */
		for (int v = 0; v < H; v++) {
			for (int u = 0; u < W; u++) {
				uint8_t *p = bgra + (v * W + u) * 4;
				const uint8_t *rgba = colours[quadrant(u, v)];
				p[0] = rgba[2];
				p[1] = rgba[1];
				p[2] = rgba[0];
				p[3] = rgba[3];
			}
		}
		frame.data[0] = bgra;
		frame.linesize[0] = W * 4;
		break;
	}
	obs_source_output_video(f->source, &frame);
}

/* Renders the source into a CANVAS texture on the calling thread (the
 * video thread) and keeps the pixels, as RGBA. */
static void render(obs_source_t *source, struct snap *out)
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
		out->fb_srgb_before = gs_framebuffer_srgb_enabled();
		obs_source_video_render(source);
		out->fb_srgb_after = gs_framebuffer_srgb_enabled();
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

	if (step == 0) {
		output(f, T + 1);
		return;
	}

	/* step 1: the source's tick took the frame and sized the textures; the
	 * render uploads it */
	render(s, &f->snap);
	f->snap.has_texrender = s->async_texrender != NULL;
	f->snap.gpu_conversion = s->async_gpu_conversion;
	f->snap.flip = s->async_flip;
	f->snap.linear_alpha = s->async_linear_alpha;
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

/* The opaque quadrants as they are in the box at the top left (upside down
 * when `flipped`), everything outside transparent. */
static void expect_quadrants(const struct snap *s, bool flipped)
{
	for (int y = 0; y < CANVAS; y++) {
		for (int x = 0; x < CANVAS; x++) {
			const uint8_t *p = pixel(s, x, y);
			if (x >= W || y >= H) {
				assert_int_equal(p[3], 0);
				continue;
			}
			const uint8_t *want = colours[quadrant(x, flipped ? H - 1 - y : y)];
			for (int i = 0; i < 4; i++) {
				if (p[i] != want[i])
					fail_msg("pixel (%d, %d) channel %d: %d, want %d", x, y, i, p[i], want[i]);
			}
		}
	}
}

/* The checker, opaque white and black within the tolerance, in the box;
 * everything outside transparent. */
static void expect_checker(const struct snap *s)
{
	for (int y = 0; y < CANVAS; y++) {
		for (int x = 0; x < CANVAS; x++) {
			const uint8_t *p = pixel(s, x, y);
			if (x >= W || y >= H) {
				assert_int_equal(p[3], 0);
				continue;
			}
			const int want = checker_white(x, y) ? 255 : 0;
			for (int i = 0; i < 3; i++) {
				if (p[i] < want - TOLERANCE || p[i] > want + TOLERANCE)
					fail_msg("pixel (%d, %d) channel %d: %d, want %d", x, y, i, p[i], want);
			}
			if (p[3] < 255 - TOLERANCE)
				fail_msg("pixel (%d, %d) alpha %d, want opaque", x, y, p[3]);
		}
	}
}

/* ------------------------------------------------------------------------ */

/* Full-range BGRA needs no conversion: no texrender; plane 0 set into the
 * first texture, drawn as it is. */
static void plain_frame_sets_the_first_texture(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});

	assert_false(s->gpu_conversion);
	assert_false(s->has_texrender);
	assert_false(s->flip);
	assert_false(s->linear_alpha);
	expect_quadrants(s, false);
	assert_int_equal(s->fb_srgb_after, s->fb_srgb_before);
}

/* The frame's flip is stored in async_flip, and the draw turns it. */
static void flip_is_stored(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .flip = true});

	assert_true(s->flip);
	expect_quadrants(s, true);
}

/* OBS_SOURCE_FRAME_LINEAR_ALPHA is stored in async_linear_alpha. */
static void linear_alpha_is_stored(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .linear_alpha = true});

	assert_true(s->linear_alpha);
	assert_false(s->flip);
	expect_quadrants(s, false);
}

/* I420 converts on the GPU: all three planes uploaded into their textures
 * and drawn through the texrender (without the chroma planes the white
 * would not be white). */
static void planar_frame_draws_every_plane_through_the_texrender(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_I420});

	assert_true(s->gpu_conversion);
	assert_true(s->has_texrender);
	expect_checker(s);
	assert_int_equal(s->fb_srgb_after, s->fb_srgb_before);
}

/* The same through NV12's two planes. */
static void two_plane_frame_draws_through_the_texrender(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_NV12});

	assert_true(s->has_texrender);
	expect_checker(s);
}

/* A limited range NV12 frame: 16 is black and 235 is white. */
static void limited_range_frame_sets_the_range(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_NV12, .limited = true});

	assert_true(s->has_texrender);
	expect_checker(s);
}

/* The range clamps a limited range frame's values before the matrix: luma
 * 16 with Cr 255 is drawn as Cr 240, a red of about 201 (Cr 255 would be
 * about 228). */
static void limited_range_frame_clamps_to_the_range(void **state)
{
	struct fixture *f = *state;
	const struct snap *s =
		render_case(f, (struct setup){.format = VIDEO_FORMAT_NV12, .limited = true, .out_of_range = true});

	assert_true(s->has_texrender);
	for (int y = 0; y < H; y++) {
		for (int x = 0; x < W; x++) {
			const uint8_t *p = pixel(s, x, y);
			if (p[0] < 201 - TOLERANCE * 2 || p[0] > 201 + TOLERANCE * 2)
				fail_msg("pixel (%d, %d) red %d, want about 201", x, y, p[0]);
			assert_true(p[1] <= TOLERANCE);
			assert_true(p[2] <= TOLERANCE);
		}
	}
}

/* A Y800 frame: one plane through the texrender (Y800_Full; the output
 * path makes a non-YUV frame full range). */
static void luma_frame_draws_one_plane_through_the_texrender(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_Y800});

	assert_true(s->gpu_conversion);
	assert_true(s->has_texrender);
	expect_checker(s);
}

/* I010 is drawn with linear output (the framebuffer sRGB flag on inside the
 * texrender, restored after): the 10-bit checker comes out the same. */
static void ten_bit_frame_draws_with_linear_output(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = render_case(f, (struct setup){.format = VIDEO_FORMAT_I010});

	assert_true(s->has_texrender);
	expect_checker(s);
	assert_int_equal(s->fb_srgb_after, s->fb_srgb_before);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(plain_frame_sets_the_first_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(flip_is_stored, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(linear_alpha_is_stored, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(planar_frame_draws_every_plane_through_the_texrender, case_setup,
						case_teardown),
		cmocka_unit_test_setup_teardown(two_plane_frame_draws_through_the_texrender, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(limited_range_frame_sets_the_range, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(limited_range_frame_clamps_to_the_range, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(luma_frame_draws_one_plane_through_the_texrender, case_setup,
						case_teardown),
		cmocka_unit_test_setup_teardown(ten_bit_frame_draws_with_linear_output, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
