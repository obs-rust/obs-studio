/* A render must not upload an async frame into textures made for a frame of
 * another size (upstream obsproject/obs-studio#14359).
 *
 * async_tick() takes the source's frame for the tick and checks the
 * textures against it (set_async_texture_size()), and the render that
 * follows uploads that frame (obs_source_update_async_video()). Between the
 * two, obs_source_show_preloaded_video() can remake the textures for the
 * preloaded frame: a Media Source does that when it is shown, or when its
 * file changes while it is shown, which runs from the source's deferred
 * update in its video_tick or from the thread that shows it. With a taller
 * preloaded frame the render then copied the tick's shorter frame into the
 * taller texture: gs_texture_set_image() reads the texture's height in rows
 * from the frame, past the end of the frame's data (the upstream crash in
 * gs_texture_set_image() under update_async_texrender()).
 *
 * The case drives the video thread one tick at a time: a tick callback
 * (which runs before the sources' ticks) outputs a short frame to an
 * unbuffered source in the program scene, whose async_tick() takes it.
 * Once the source has rendered at the short size, the source's own
 * video_tick (which runs after its async_tick()) preloads a taller frame
 * and shows it, as the Media Source does. The next tick's callback, before
 * any async_tick() can resize the textures again, reads what the render
 * left: the textures must have the size of a frame the render could have
 * uploaded into them. With the bug the texture is the preloaded frame's
 * height while the render uploaded the short frame.
 *
 * Making textures needs core video, so the case runs (under xvfb-run) on
 * Linux and skips without a display. */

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

#define SOURCE_ID "test_source_preloaded_render_size_source"

#define CANVAS 16
#define CANVAS_FPS 30
#define W 64
#define SHORT_H 2
#define TALL_H 512
#define SEC 1000000000ULL
#define T (1000ULL * SEC)
/* How long the case waits for its ticks. */
#define WAIT_LIMIT_NS (8ULL * SEC)
/* How many ticks the case may take. */
#define MAX_STEPS 60

static bool obs_up;

enum phase {
	/* outputting short frames until one rendered at the short size */
	PHASE_SHORT,
	/* the source's next video_tick preloads and shows the tall frame */
	PHASE_ARMED,
	/* shown; the next callback reads what the render left */
	PHASE_SHOWN,
	PHASE_DONE,
};

struct snap {
	uint32_t async_width;
	uint32_t async_height;
	uint32_t tex_width;
	uint32_t tex_height;
	/* the height of the frame the render uploaded (the tick's frame) */
	uint32_t frame_height;
};

struct fixture {
	obs_source_t *source;
	obs_source_t *scene_source;
	enum phase phase;
	int step;
	uint64_t ts;
	/* the height of the frame async_tick() took in the shown tick */
	uint32_t shown_frame_height;
	struct snap snap;
};

static pthread_mutex_t drive_mutex;
static struct fixture *driven;

static uint8_t short_data[W * 4 * SHORT_H];
static uint8_t tall_data[W * 4 * TALL_H];

static const char *source_name(void *unused)
{
	UNUSED_PARAMETER(unused);
	return "preloaded render size";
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

static uint32_t source_width(void *data)
{
	UNUSED_PARAMETER(data);
	return W;
}

static uint32_t source_height(void *data)
{
	UNUSED_PARAMETER(data);
	return SHORT_H;
}

static void bgra_frame(struct obs_source_frame *frame, uint8_t *data, uint32_t height, uint64_t ts)
{
	memset(frame, 0, sizeof(*frame));
	frame->width = W;
	frame->height = height;
	frame->format = VIDEO_FORMAT_BGRA;
	frame->full_range = true;
	frame->timestamp = ts;
	frame->data[0] = data;
	frame->linesize[0] = W * 4;
	video_format_get_parameters_for_format(VIDEO_CS_SRGB, VIDEO_RANGE_FULL, VIDEO_FORMAT_BGRA, frame->color_matrix,
					       frame->color_range_min, frame->color_range_max);
}

/* The source's own tick, after its async_tick(): the Media Source's
 * deferred update or activation showing its preloaded first frame. */
static void source_video_tick(void *data, float seconds)
{
	obs_source_t *source = data;
	UNUSED_PARAMETER(seconds);

	pthread_mutex_lock(&drive_mutex);
	struct fixture *f = driven;
	if (f && f->source == source && f->phase == PHASE_ARMED) {
		pthread_mutex_lock(&source->async_mutex);
		f->shown_frame_height = source->cur_async_frame ? source->cur_async_frame->height : 0;
		pthread_mutex_unlock(&source->async_mutex);

		struct obs_source_frame tall;
		bgra_frame(&tall, tall_data, TALL_H, f->ts);
		obs_source_preload_video(source, &tall);
		obs_source_show_preloaded_video(source);
		f->phase = PHASE_SHOWN;
	}
	pthread_mutex_unlock(&drive_mutex);
}

static void output_short(struct fixture *f)
{
	struct obs_source_frame frame;
	f->ts += SEC / CANVAS_FPS;
	bgra_frame(&frame, short_data, SHORT_H, f->ts);
	obs_source_output_video(f->source, &frame);
}

/* Runs before every source's tick, so it sees what the last render left
 * before any async_tick() changes the textures. */
static void tick(void *param, float seconds)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(seconds);

	pthread_mutex_lock(&drive_mutex);
	struct fixture *f = driven;
	if (!f || f->phase == PHASE_DONE) {
		pthread_mutex_unlock(&drive_mutex);
		return;
	}

	struct obs_source *s = f->source;
	if (f->phase == PHASE_SHOWN) {
		obs_enter_graphics();
		f->snap.async_width = s->async_width;
		f->snap.async_height = s->async_height;
		f->snap.tex_width = s->async_textures[0] ? gs_texture_get_width(s->async_textures[0]) : 0;
		f->snap.tex_height = s->async_textures[0] ? gs_texture_get_height(s->async_textures[0]) : 0;
		f->snap.frame_height = f->shown_frame_height;
		obs_leave_graphics();
		f->phase = PHASE_DONE;
	} else if (f->phase == PHASE_SHORT && f->step > 2 && s->async_height == SHORT_H && s->async_textures[0] &&
		   s->async_last_rendered_ts == f->ts) {
		/* the short frame rendered: the next frame's tick shows the
		 * tall preload after async_tick() took a short frame */
		output_short(f);
		f->phase = PHASE_ARMED;
	} else if (f->step + 1 >= MAX_STEPS) {
		f->phase = PHASE_DONE;
	} else {
		output_short(f);
	}
	f->step++;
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
		.get_width = source_width,
		.get_height = source_height,
		.video_tick = source_video_tick,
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

static void shown_preload_does_not_take_a_stale_upload(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up) {
		skip();
		return;
	}

	struct fixture *f = calloc(1, sizeof(*f));
	assert_non_null(f);
	f->ts = T;
	f->source = obs_source_create(SOURCE_ID, "preloaded render size source", NULL, NULL);
	assert_non_null(f->source);
	/* each tick takes the newest frame */
	obs_source_set_async_unbuffered(f->source, true);

	obs_scene_t *scene = obs_scene_create("preloaded render size scene");
	assert_non_null(scene);
	f->scene_source = obs_scene_get_source(scene);
	assert_non_null(obs_scene_add(scene, f->source));
	obs_set_output_source(0, f->scene_source);

	pthread_mutex_lock(&drive_mutex);
	driven = f;
	pthread_mutex_unlock(&drive_mutex);

	const uint64_t begin = os_gettime_ns();
	bool done = false;
	while (!done && os_gettime_ns() - begin < WAIT_LIMIT_NS) {
		os_sleep_ms(5);
		pthread_mutex_lock(&drive_mutex);
		done = f->phase == PHASE_DONE;
		pthread_mutex_unlock(&drive_mutex);
	}
	pthread_mutex_lock(&drive_mutex);
	driven = NULL;
	struct snap snap = f->snap;
	const uint32_t shown_frame_height = f->shown_frame_height;
	pthread_mutex_unlock(&drive_mutex);

	obs_set_output_source(0, NULL);
	obs_source_output_video(f->source, NULL);
	obs_scene_release(scene);
	obs_source_remove(f->source);
	obs_source_release(f->source);
	free(f);

	assert_true(done);
	/* async_tick() of the shown tick took a short frame, and the render
	 * uploaded it */
	assert_int_equal(shown_frame_height, SHORT_H);

	fprintf(stderr, "after the render: async %ux%u, texture %ux%u, uploaded frame height %u\n", snap.async_width,
		snap.async_height, snap.tex_width, snap.tex_height, snap.frame_height);
	/* the textures fit the frame the render uploaded into them */
	assert_int_equal(snap.async_width, W);
	assert_int_equal(snap.tex_width, W);
	assert_int_equal(snap.async_height, snap.frame_height);
	assert_int_equal(snap.tex_height, snap.frame_height);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(shown_preload_does_not_take_a_stale_upload),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
