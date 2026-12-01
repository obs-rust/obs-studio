/* The source profiler's GPU time on OpenGL (obs-rust/obs-studio#5924): with
 * the profiler and GPU timing on, a source that draws gets a GPU render time,
 * and a scene's GPU time contains the GPU time of its items.
 *
 * The profiler reads a frame's GPU timers only when that frame has a timer
 * range (gs_timer_range_create). The OpenGL module times with GL_TIMESTAMP
 * queries, or, when the driver has none (GL_QUERY_COUNTER_BITS is 0, as on
 * macOS), with a chain of GL_TIME_ELAPSED queries inside the range. The test
 * graph runs this file twice: as it is, and with OBS_GL_TIMER_ELAPSED=1, which
 * makes the module use the chain on any driver. The module logs which one it
 * uses.
 *
 * Core video runs with the OpenGL module at 30 fps. A scene holds two sources
 * of this test, which each draw a few solid sprites; the first signals each
 * tick.
 *
 * Core video needs a graphics module, and libobs needs an X display on Linux,
 * so the cases skip without one (run under xvfb-run).
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <obs.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/source-profiler.h>
#include <util/threading.h>

#define DRAW_ID "test_source_profiler_gpu_draw"
#define TIMEOUT_MS 5000
#define SIZE 256
#define SPRITES 8
/* Frames to wait for results: the enables apply at the next frame begins (the
 * GPU one a frame after the CPU one), and a sample is collected one frame
 * later. */
#define FRAMES_TO_COLLECT 10
/* Frames for a disable to apply. */
#define FRAMES_TO_APPLY 3

#define MODE_PREFIX "OpenGL GPU timers: "
#define MODE_CHAINED MODE_PREFIX "chained time-elapsed queries"

static int obs_up;
static os_event_t *tick_event;
static obs_scene_t *scene;
static obs_source_t *first;
static obs_source_t *second;

static pthread_mutex_t mode_mutex = PTHREAD_MUTEX_INITIALIZER;
static char mode_line[512];

static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)lvl;
	(void)p;
	char line[512];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), msg, copy);
	va_end(copy);
	if (strncmp(line, MODE_PREFIX, strlen(MODE_PREFIX)) != 0)
		return;
	pthread_mutex_lock(&mode_mutex);
	snprintf(mode_line, sizeof(mode_line), "%s", line);
	pthread_mutex_unlock(&mode_mutex);
}

/* ------------------------------------------------------------------------- */
/* the sources */

static const char *draw_name(void *type_data)
{
	(void)type_data;
	return "gpu draw";
}

static void *draw_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void draw_destroy(void *data)
{
	(void)data;
}

static uint32_t draw_size(void *data)
{
	(void)data;
	return SIZE;
}

static void draw_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	gs_effect_t *solid = obs_get_base_effect(OBS_EFFECT_SOLID);
	gs_eparam_t *color = gs_effect_get_param_by_name(solid, "color");
	struct vec4 white;
	vec4_set(&white, 1.0f, 1.0f, 1.0f, 1.0f);
	gs_effect_set_vec4(color, &white);
	while (gs_effect_loop(solid, "Solid")) {
		for (int i = 0; i < SPRITES; i++)
			gs_draw_sprite(NULL, 0, SIZE, SIZE);
	}
}

static void draw_tick(void *data, float seconds)
{
	(void)seconds;
	if (data == first)
		os_event_signal(tick_event);
}

/* Waits for `frames` ticks that come after the call. tick_event is an auto
 * event that every tick signals, so a tick nobody waited for (one between
 * cases, say) leaves it set; clear that first, or the first wait returns at
 * once without a frame having passed (#6043, #6047). */
static void wait_frames(int frames)
{
	os_event_reset(tick_event);
	for (int i = 0; i < frames; i++) {
		if (os_event_timedwait(tick_event, TIMEOUT_MS) != 0) {
			fprintf(stderr, "no video tick within %d ms\n", TIMEOUT_MS);
			fail();
		}
	}
}

struct results {
	profiler_result_t scene, first, second;
};

static void profile(bool gpu, struct results *r)
{
	source_profiler_enable(true);
	source_profiler_gpu_enable(gpu);
	wait_frames(FRAMES_TO_COLLECT);
	memset(r, 0, sizeof(*r));
	bool found = source_profiler_fill_result(obs_scene_get_source(scene), &r->scene) &&
		     source_profiler_fill_result(first, &r->first) && source_profiler_fill_result(second, &r->second);
	source_profiler_gpu_enable(false);
	source_profiler_enable(false);
	wait_frames(FRAMES_TO_APPLY);
	assert_true(found);
}

static void print(const char *name, const profiler_result_t *r)
{
	fprintf(stderr, "%s: gpu avg %llu max %llu sum %llu ns\n", name, (unsigned long long)r->render_gpu_avg,
		(unsigned long long)r->render_gpu_max, (unsigned long long)r->render_gpu_sum);
}

/* ------------------------------------------------------------------------- */
/* cases */

static void the_module_logs_its_timer_mode(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	char line[sizeof(mode_line)];
	pthread_mutex_lock(&mode_mutex);
	snprintf(line, sizeof(line), "%s", mode_line);
	pthread_mutex_unlock(&mode_mutex);
	fprintf(stderr, "%s\n", line);

	const char *forced = getenv("OBS_GL_TIMER_ELAPSED");
	if (forced && *forced && strcmp(forced, "0") != 0)
		assert_true(strncmp(line, MODE_CHAINED, strlen(MODE_CHAINED)) == 0);
	else
		assert_true(strncmp(line, MODE_PREFIX, strlen(MODE_PREFIX)) == 0);
}

static void cpu_only_gives_no_gpu_time(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct results r;
	profile(false, &r);
	assert_true(r.first.render_sum > 0);
	assert_int_equal(r.first.render_gpu_avg, 0);
	assert_int_equal(r.first.render_gpu_max, 0);
	assert_int_equal(r.first.render_gpu_sum, 0);
	assert_int_equal(r.scene.render_gpu_sum, 0);
}

static void gpu_on_measures_the_gpu_time(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	struct results r;
	profile(true, &r);
	print("scene", &r.scene);
	print("first", &r.first);
	print("second", &r.second);
	assert_true(r.first.render_sum > 0);
	assert_true(r.first.render_gpu_sum > 0);
	assert_true(r.first.render_gpu_avg > 0);
	assert_true(r.first.render_gpu_max >= r.first.render_gpu_avg);
	assert_true(r.second.render_gpu_sum > 0);
	/* A scene's GPU time contains its items' */
	assert_true(r.scene.render_gpu_sum >= r.first.render_gpu_sum + r.second.render_gpu_sum);
}

/* ------------------------------------------------------------------------- */

static int group_setup(void **state)
{
	(void)state;
	base_set_log_handler(log_handler, NULL);
	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0)
		return -1;

	obs_up = obs_startup("en-US", NULL, NULL);
	if (!obs_up)
		return 0;
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	if (!obs_reset_audio(&oai))
		return -1;
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = SIZE,
		.base_height = SIZE,
		.output_width = SIZE,
		.output_height = SIZE,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		obs_up = 0;
		return 0;
	}

	struct obs_source_info info = {
		.id = DRAW_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = draw_name,
		.create = draw_create,
		.destroy = draw_destroy,
		.get_width = draw_size,
		.get_height = draw_size,
		.video_render = draw_render,
		.video_tick = draw_tick,
	};
	obs_register_source(&info);

	first = obs_source_create(DRAW_ID, "gpu draw 1", NULL, NULL);
	second = obs_source_create(DRAW_ID, "gpu draw 2", NULL, NULL);
	scene = obs_scene_create("gpu scene");
	if (!first || !second || !scene)
		return -1;
	obs_scene_add(scene, first);
	obs_scene_add(scene, second);
	obs_set_output_source(0, obs_scene_get_source(scene));
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		source_profiler_enable(false);
		obs_set_output_source(0, NULL);
		obs_scene_release(scene);
		obs_wait_for_destroy_queue();
		obs_source_release(second);
		obs_source_release(first);
		obs_wait_for_destroy_queue();
		obs_shutdown();
	}
	base_set_log_handler(NULL, NULL);
	os_event_destroy(tick_event);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(the_module_logs_its_timer_mode),
		cmocka_unit_test(cpu_only_gives_no_gpu_time),
		cmocka_unit_test(gpu_on_measures_the_gpu_time),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
