/* Characterize set_async_texture_size() and its init_gpu_conversion() step
 * (#5951), through the real libobs (hybrid and the C reference).
 *
 * async_tick() runs it on the video thread for the frame it takes, and
 * stores the result in async_update_texture. A frame of the size, format,
 * range and transfer the source's textures already have changes nothing.
 * Any other frame stores those five values, destroys every async texture
 * and previous texture and both texrenders, and makes new ones: a frame
 * the GPU converts (I420, NV12) gets a texrender and one texture per
 * converted plane at the plan's size and format (async_channel_count,
 * async_convert_width, async_convert_height, async_texture_formats); a
 * frame that needs no conversion (full-range BGRA) one texture of the
 * frame's size. With deinterlacing on, the previous textures are made too
 * (set_deinterlace_texture_size()). It returns whether the first texture
 * exists.
 *
 * The cases drive the video thread one tick at a time, as
 * test_source_async_textures does: a tick callback outputs a frame to an
 * unbuffered source, whose own tick (after the callbacks) takes it; the
 * next tick's callback reads the fields, the textures' sizes and formats
 * and async_update_texture, on the video thread. The source is in no
 * scene, so nothing renders it. A rebuild shows on a texture the test
 * plants in a slot the frame does not use: the rebuild destroys it and
 * leaves NULL; an unchanged frame leaves it.
 *
 * Left to the Rust swap's Tier 3 call-sequence parity, not observable here:
 * the order of the stores, the destroys and the creates, the graphics
 * context, and the reads of the five values.
 *
 * These are characterized, not endorsed. Making textures needs core video,
 * so the cases run (under xvfb-run) on Linux and skip without a display. */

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

#define SOURCE_ID "test_source_async_texture_size_source"

#define CANVAS 16
#define CANVAS_FPS 30
#define W 8
#define H 6
/* Past any OpenGL driver's GL_MAX_TEXTURE_SIZE: the texture is not made. */
#define TOO_WIDE 65536
#define SEC 1000000000ULL
#define T (1000ULL * SEC)
/* How long a case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)
/* How many ticks a case waits for its frame. */
#define MAX_STEPS 60

static bool obs_up;

/* One frame step 0 outputs. */
struct setup {
	enum video_format format;
	uint32_t width;
	uint32_t height;
	/* a limited range frame (the default is full range) */
	bool limited;
	enum video_trc trc;
	uint64_t ts;
};

/* What the next tick's callback read. */
struct snap {
	bool seen;
	bool update;
	uint32_t width;
	uint32_t height;
	enum video_format format;
	bool full_range;
	uint8_t trc;
	bool gpu_conversion;
	bool has_texrender;
	bool has_prev_texrender;
	int channels;
	uint32_t convert_width[MAX_AV_PLANES];
	uint32_t convert_height[MAX_AV_PLANES];
	enum gs_color_format texture_formats[MAX_AV_PLANES];
	gs_texture_t *tex[MAX_AV_PLANES];
	uint32_t tex_width[MAX_AV_PLANES];
	uint32_t tex_height[MAX_AV_PLANES];
	enum gs_color_format tex_format[MAX_AV_PLANES];
	gs_texture_t *prev[MAX_AV_PLANES];
	uint32_t prev_width[MAX_AV_PLANES];
	uint32_t prev_height[MAX_AV_PLANES];
	enum gs_color_format prev_format[MAX_AV_PLANES];
};

struct fixture;
/* Returns true when the case is done. */
typedef bool (*step_fn)(struct fixture *f, int step);

struct fixture {
	obs_source_t *source;
	struct setup setup;
	struct snap snap;
	/* the texture planted in async_prev_textures[plant_slot] and
	 * async_textures[plant_slot], or NULL */
	gs_texture_t *planted_prev;
	gs_texture_t *planted_tex;
	int plant_slot;

	/* the tick driver: run(f, step) on the video thread until it returns
	 * true, at most MAX_STEPS times */
	step_fn run;
	int step;
	bool done;
};

static pthread_mutex_t drive_mutex;
static struct fixture *driven;

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "async texture size";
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
		f->done = f->run(f, f->step) || f->step + 1 >= MAX_STEPS;
		f->step++;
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
	f->source = obs_source_create(SOURCE_ID, "async texture size source", NULL, NULL);
	assert_non_null(f->source);
	/* each tick takes the newest frame */
	obs_source_set_async_unbuffered(f->source, true);
	*state = f;
	return 0;
}

/* Runs `run` on the video thread, a tick at a time, until it is done. */
static void drive(struct fixture *f, step_fn run)
{
	pthread_mutex_lock(&drive_mutex);
	f->run = run;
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

static bool idle(struct fixture *f, int step)
{
	UNUSED_PARAMETER(f);
	return step >= 2;
}

static int case_teardown(void **state)
{
	struct fixture *f = *state;

	if (!f)
		return 0;
	obs_source_output_video(f->source, NULL);
	/* the frames the source held go with the next ticks */
	drive(f, idle);
	/* obs_source_destroy() destroys the source's textures, the planted ones
	 * included */
	obs_source_remove(f->source);
	obs_source_release(f->source);
	free(f);
	return 0;
}

/* Queues one frame of the setup (cache_video() copies it). */
static void output(struct fixture *f)
{
	const struct setup *c = &f->setup;
	static uint8_t data[TOO_WIDE * 4];
	struct obs_source_frame frame = {
		.width = c->width,
		.height = c->height,
		.format = c->format,
		.full_range = !c->limited,
		.timestamp = c->ts,
		.trc = c->trc,
	};
	const enum video_range_type range = c->limited ? VIDEO_RANGE_PARTIAL : VIDEO_RANGE_FULL;
	video_format_get_parameters_for_format(VIDEO_CS_709, range, c->format, frame.color_matrix,
					       frame.color_range_min, frame.color_range_max);

	switch (c->format) {
	case VIDEO_FORMAT_I420:
		frame.data[0] = data;
		frame.data[1] = data;
		frame.data[2] = data;
		frame.linesize[0] = c->width;
		frame.linesize[1] = c->width / 2;
		frame.linesize[2] = c->width / 2;
		break;
	case VIDEO_FORMAT_NV12:
		frame.data[0] = data;
		frame.data[1] = data;
		frame.linesize[0] = c->width;
		frame.linesize[1] = c->width;
		break;
	default:
		frame.data[0] = data;
		frame.linesize[0] = c->width * 4;
		break;
	}
	assert_true((size_t)frame.linesize[0] * c->height <= sizeof(data));
	obs_source_output_video(f->source, &frame);
}

/* Reads what the source's last tick left, on the video thread. */
static void read_fields(obs_source_t *s, struct snap *out)
{
	memset(out, 0, sizeof(*out));
	out->seen = true;
	out->update = s->async_update_texture;
	out->width = s->async_width;
	out->height = s->async_height;
	out->format = s->async_format;
	out->full_range = s->async_full_range;
	out->trc = s->async_trc;
	out->gpu_conversion = s->async_gpu_conversion;
	out->has_texrender = s->async_texrender != NULL;
	out->has_prev_texrender = s->async_prev_texrender != NULL;
	out->channels = s->async_channel_count;

	obs_enter_graphics();
	for (size_t c = 0; c < MAX_AV_PLANES; c++) {
		out->convert_width[c] = s->async_convert_width[c];
		out->convert_height[c] = s->async_convert_height[c];
		out->texture_formats[c] = s->async_texture_formats[c];
		out->tex[c] = s->async_textures[c];
		if (out->tex[c]) {
			out->tex_width[c] = gs_texture_get_width(out->tex[c]);
			out->tex_height[c] = gs_texture_get_height(out->tex[c]);
			out->tex_format[c] = gs_texture_get_color_format(out->tex[c]);
		}
		out->prev[c] = s->async_prev_textures[c];
		if (out->prev[c]) {
			out->prev_width[c] = gs_texture_get_width(out->prev[c]);
			out->prev_height[c] = gs_texture_get_height(out->prev[c]);
			out->prev_format[c] = gs_texture_get_color_format(out->prev[c]);
		}
	}
	obs_leave_graphics();
}

/* Whether the source's tick has taken the frame of the setup. */
static bool took(obs_source_t *s, uint64_t ts)
{
	pthread_mutex_lock(&s->async_mutex);
	const bool taken = s->cur_async_frame && s->cur_async_frame->timestamp == ts;
	pthread_mutex_unlock(&s->async_mutex);
	return taken;
}

/* Step 0 outputs the frame; once the source's tick took it, the fields are
 * read. */
static bool run_case(struct fixture *f, int step)
{
	obs_source_t *s = f->source;

	if (step == 0) {
		output(f);
		return false;
	}
	if (!took(s, f->setup.ts))
		return false;
	read_fields(s, &f->snap);
	return true;
}

static const struct snap *size_case(struct fixture *f, struct setup setup)
{
	if (!setup.width)
		setup.width = W;
	if (!setup.height)
		setup.height = H;
	if (!setup.trc)
		setup.trc = VIDEO_TRC_SRGB;
	if (!setup.ts)
		setup.ts = T + 1;
	f->setup = setup;
	/* a few ticks first, so the source ticked at least once */
	drive(f, idle);
	drive(f, run_case);
	assert_true(f->snap.seen);
	return &f->snap;
}

/* Plants a texture of its own in async_textures[slot] and
 * async_prev_textures[slot] (slots the frames of the case do not use), on
 * the video thread, as a tick callback. */
static bool plant(struct fixture *f, int step)
{
	UNUSED_PARAMETER(step);
	obs_source_t *s = f->source;

	/* no cmocka assert off the test thread: a slot in use plants nothing,
	 * and the test thread fails on the NULL */
	f->planted_tex = NULL;
	f->planted_prev = NULL;
	if (s->async_textures[f->plant_slot] || s->async_prev_textures[f->plant_slot])
		return true;
	obs_enter_graphics();
	f->planted_tex = gs_texture_create(2, 2, GS_RGBA, 1, NULL, GS_DYNAMIC);
	f->planted_prev = gs_texture_create(2, 2, GS_RGBA, 1, NULL, GS_DYNAMIC);
	obs_leave_graphics();
	s->async_textures[f->plant_slot] = f->planted_tex;
	s->async_prev_textures[f->plant_slot] = f->planted_prev;
	return true;
}

static void plant_textures(struct fixture *f, int slot)
{
	f->plant_slot = slot;
	drive(f, plant);
	assert_non_null(f->planted_tex);
	assert_non_null(f->planted_prev);
}

/* ------------------------------------------------------------------------ */

/* Full-range BGRA needs no conversion: the five values stored, no GPU
 * conversion, no texrender, one texture of the frame's size and format,
 * the textures made. */
static void plain_frame_makes_one_texture(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});

	assert_true(s->update);
	assert_int_equal(s->width, W);
	assert_int_equal(s->height, H);
	assert_int_equal(s->format, VIDEO_FORMAT_BGRA);
	assert_true(s->full_range);
	assert_int_equal(s->trc, VIDEO_TRC_SRGB);
	assert_false(s->gpu_conversion);
	assert_false(s->has_texrender);
	assert_non_null(s->tex[0]);
	assert_int_equal(s->tex_width[0], W);
	assert_int_equal(s->tex_height[0], H);
	assert_int_equal(s->tex_format[0], GS_BGRA);
	for (size_t c = 1; c < MAX_AV_PLANES; c++)
		assert_null(s->tex[c]);
	/* no deinterlacing: no previous textures */
	assert_false(s->has_prev_texrender);
	for (size_t c = 0; c < MAX_AV_PLANES; c++)
		assert_null(s->prev[c]);
}

/* I420 converts on the GPU: a texrender and three textures, luma at the
 * frame's size and two half-size chroma planes, all GS_R8, as the plan's
 * sizes and formats stored in the source. */
static void planar_frame_converts_on_the_gpu(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_I420, .limited = true});

	assert_true(s->update);
	assert_int_equal(s->format, VIDEO_FORMAT_I420);
	assert_false(s->full_range);
	assert_true(s->gpu_conversion);
	assert_true(s->has_texrender);
	assert_int_equal(s->channels, 3);
	const uint32_t widths[3] = {W, W / 2, W / 2};
	const uint32_t heights[3] = {H, H / 2, H / 2};
	for (size_t c = 0; c < 3; c++) {
		assert_int_equal(s->convert_width[c], widths[c]);
		assert_int_equal(s->convert_height[c], heights[c]);
		assert_int_equal(s->texture_formats[c], GS_R8);
		assert_non_null(s->tex[c]);
		assert_int_equal(s->tex_width[c], widths[c]);
		assert_int_equal(s->tex_height[c], heights[c]);
		assert_int_equal(s->tex_format[c], GS_R8);
	}
	for (size_t c = 3; c < MAX_AV_PLANES; c++)
		assert_null(s->tex[c]);
}

/* NV12's two planes: luma GS_R8 and the half-size chroma pair GS_R8G8. */
static void two_plane_frame_converts_on_the_gpu(void **state)
{
	struct fixture *f = *state;
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_NV12, .limited = true});

	assert_true(s->gpu_conversion);
	assert_true(s->has_texrender);
	assert_int_equal(s->channels, 2);
	assert_int_equal(s->tex_format[0], GS_R8);
	assert_int_equal(s->tex_width[0], W);
	assert_int_equal(s->tex_format[1], GS_R8G8);
	assert_int_equal(s->tex_width[1], W / 2);
	assert_int_equal(s->tex_height[1], H / 2);
	assert_null(s->tex[2]);
}

/* A second frame of the same size, format, range and transfer changes
 * nothing: the textures stay (the planted ones too) and it returns true. */
static void unchanged_frame_keeps_the_textures(void **state)
{
	struct fixture *f = *state;
	const struct snap *first = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});
	gs_texture_t *tex = first->tex[0];
	assert_non_null(tex);

	plant_textures(f, 5);
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .ts = T + 2});

	assert_true(s->update);
	assert_ptr_equal(s->tex[0], tex);
	assert_ptr_equal(s->tex[5], f->planted_tex);
	assert_ptr_equal(s->prev[5], f->planted_prev);
}

/* A frame that differs in any of the five values rebuilds: every texture
 * and previous texture destroyed and left NULL (the planted ones too), the
 * new values stored. Here BGRA after I420: the texrender gone, one
 * texture. */
static void changed_format_rebuilds_the_textures(void **state)
{
	struct fixture *f = *state;
	const struct snap *first = size_case(f, (struct setup){.format = VIDEO_FORMAT_I420, .limited = true});
	assert_true(first->has_texrender);

	plant_textures(f, 5);
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .ts = T + 2});

	assert_true(s->update);
	assert_int_equal(s->format, VIDEO_FORMAT_BGRA);
	assert_true(s->full_range);
	assert_false(s->gpu_conversion);
	assert_false(s->has_texrender);
	assert_int_equal(s->tex_format[0], GS_BGRA);
	for (size_t c = 1; c < MAX_AV_PLANES; c++)
		assert_null(s->tex[c]);
	assert_null(s->prev[5]);
}

/* The size alone rebuilds too: a texture of the new size. */
static void changed_size_rebuilds_the_textures(void **state)
{
	struct fixture *f = *state;
	size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});

	plant_textures(f, 5);
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .width = 2 * W, .ts = T + 2});

	assert_true(s->update);
	assert_int_equal(s->width, 2 * W);
	assert_int_equal(s->tex_width[0], 2 * W);
	assert_int_equal(s->tex_height[0], H);
	assert_null(s->tex[5]);
	assert_null(s->prev[5]);
}

/* The transfer alone rebuilds too: PQ BGRA is still one plain texture, of
 * GS_RGBA16F (convert_video_format()). */
static void changed_transfer_rebuilds_the_textures(void **state)
{
	struct fixture *f = *state;
	size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});

	plant_textures(f, 5);
	const struct snap *s =
		size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .trc = VIDEO_TRC_PQ, .ts = T + 2});

	assert_int_equal(s->trc, VIDEO_TRC_PQ);
	assert_null(s->tex[5]);
	assert_non_null(s->tex[0]);
	assert_int_equal(s->tex_format[0], GS_RGBA16F);
}

/* With deinterlacing on, the rebuild makes the previous textures as well:
 * one plain one for BGRA. */
static void deinterlacing_makes_the_previous_texture(void **state)
{
	struct fixture *f = *state;
	obs_source_set_deinterlace_mode(f->source, OBS_DEINTERLACE_MODE_BLEND);
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA});

	assert_true(s->update);
	assert_non_null(s->tex[0]);
	assert_false(s->has_prev_texrender);
	assert_non_null(s->prev[0]);
	assert_int_equal(s->prev_width[0], W);
	assert_int_equal(s->prev_height[0], H);
	assert_int_equal(s->prev_format[0], GS_BGRA);
	for (size_t c = 1; c < MAX_AV_PLANES; c++)
		assert_null(s->prev[c]);
}

/* And for a GPU-converted frame, the previous texrender and a previous
 * texture per plane. */
static void deinterlacing_makes_the_previous_planes(void **state)
{
	struct fixture *f = *state;
	obs_source_set_deinterlace_mode(f->source, OBS_DEINTERLACE_MODE_BLEND);
	const struct snap *s = size_case(f, (struct setup){.format = VIDEO_FORMAT_I420, .limited = true});

	assert_true(s->gpu_conversion);
	assert_true(s->has_texrender);
	assert_true(s->has_prev_texrender);
	for (size_t c = 0; c < 3; c++) {
		assert_non_null(s->prev[c]);
		assert_int_equal(s->prev_width[c], s->convert_width[c]);
		assert_int_equal(s->prev_height[c], s->convert_height[c]);
		assert_int_equal(s->prev_format[c], GS_R8);
	}
	assert_null(s->prev[3]);
}

/* A texture the graphics cannot make (wider than any GL_MAX_TEXTURE_SIZE)
 * leaves the first texture NULL, and the result is false; the values are
 * stored all the same. */
static void failed_texture_returns_false(void **state)
{
	struct fixture *f = *state;
	const struct snap *s =
		size_case(f, (struct setup){.format = VIDEO_FORMAT_BGRA, .width = TOO_WIDE, .height = 1});

	assert_false(s->update);
	assert_int_equal(s->width, TOO_WIDE);
	assert_int_equal(s->height, 1);
	assert_null(s->tex[0]);
	assert_false(s->has_texrender);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(plain_frame_makes_one_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(planar_frame_converts_on_the_gpu, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(two_plane_frame_converts_on_the_gpu, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(unchanged_frame_keeps_the_textures, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(changed_format_rebuilds_the_textures, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(changed_size_rebuilds_the_textures, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(changed_transfer_rebuilds_the_textures, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(deinterlacing_makes_the_previous_texture, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(deinterlacing_makes_the_previous_planes, case_setup, case_teardown),
		cmocka_unit_test_setup_teardown(failed_texture_returns_false, case_setup, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
