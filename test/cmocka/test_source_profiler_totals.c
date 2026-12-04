/* The source profiler's plugin totals (obs-rust/obs-studio#5936, step 2 of
 * #4513): with the profiler on, obs_shutdown() writes one block to the log,
 * a header and one line for each plugin with its render and tick time per
 * frame and its late frames.
 *
 * Core video runs with the OpenGL module at 30 fps (a limit of 33.3 ms). A
 * scene holds a quick source of this test, which signals each tick, and a
 * source of the late_source_stub module, whose video_render busy-waits for
 * 45 ms. The case starts and shuts libobs down itself, so it can check the
 * lines that obs_shutdown() writes. The log handler keeps the info lines.
 * The stub's GPU source (#6087) keeps a texture until it is destroyed, so
 * the stub's line has a GPU memory peak and nothing not freed.
 *
 * Core video needs a graphics module, and libobs needs an X display on Linux,
 * so the case skips without one (run under xvfb-run).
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

#define TICKER_ID "test_source_profiler_totals_ticker"
#define TIMEOUT_MS 5000
/* Profiled frames before the shutdown: the enable applies at the next frame
 * begin, and a sample is collected one frame later. */
#define FRAMES 8

#define HEADER "Source profiler: plugin totals over "
#define STUB_LINE "  late_source_stub: render "
#define CORE_LINE "  core: render "

static os_event_t *tick_event;

static pthread_mutex_t lines_mutex = PTHREAD_MUTEX_INITIALIZER;
static char lines[4096];

static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl != LOG_INFO)
		return;
	char line[512];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), msg, copy);
	va_end(copy);
	if (strncmp(line, HEADER, strlen(HEADER)) != 0 && strncmp(line, "  ", 2) != 0)
		return;
	pthread_mutex_lock(&lines_mutex);
	if (strlen(lines) + strlen(line) + 2 < sizeof(lines)) {
		strcat(lines, line);
		strcat(lines, "\n");
	}
	pthread_mutex_unlock(&lines_mutex);
}

/* ------------------------------------------------------------------------- */
/* the ticker */

static const char *ticker_name(void *type_data)
{
	(void)type_data;
	return "totals ticker";
}

static void *ticker_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
}

static void ticker_destroy(void *data)
{
	(void)data;
}

static uint32_t ticker_size(void *data)
{
	(void)data;
	return 8;
}

static void ticker_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
}

static void ticker_tick(void *data, float seconds)
{
	(void)data;
	(void)seconds;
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

/* The number after `key` in `line`, or -1. */
static double number_after(const char *line, const char *key)
{
	const char *at = strstr(line, key);
	return at ? strtod(at + strlen(key), NULL) : -1.0;
}

/* The late frames of a plugin line: the number after its tick time. */
static long late_frames(const char *line)
{
	const char *tick = strstr(line, ", tick ");
	const char *at = tick ? strstr(tick, " ms per frame, ") : NULL;
	assert_non_null(at);
	return strtol(at + strlen(" ms per frame, "), NULL, 10);
}

/* ------------------------------------------------------------------------- */
/* the case */

static void shutdown_writes_the_plugin_totals(void **state)
{
	(void)state;
	if (!obs_startup("en-US", NULL, NULL))
		skip();
	struct obs_audio_info oai = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	assert_true(obs_reset_audio(&oai));
	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 30,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		skip();
	}

	obs_module_t *module = NULL;
	assert_int_equal(obs_open_module(&module, LATE_STUB_PATH, ""), MODULE_SUCCESS);
	assert_true(obs_init_module(module));

	struct obs_source_info info = {
		.id = TICKER_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = ticker_name,
		.create = ticker_create,
		.destroy = ticker_destroy,
		.get_width = ticker_size,
		.get_height = ticker_size,
		.video_render = ticker_render,
		.video_tick = ticker_tick,
	};
	obs_register_source(&info);

	obs_source_t *ticker = obs_source_create(TICKER_ID, "totals ticker", NULL, NULL);
	obs_source_t *slow = obs_source_create("late_stub_slow", "totals slow item", NULL, NULL);
	obs_source_t *gpu = obs_source_create("late_stub_gpu", "totals gpu item", NULL, NULL);
	obs_scene_t *scene = obs_scene_create("totals scene");
	assert_non_null(ticker);
	assert_non_null(slow);
	assert_non_null(gpu);
	assert_non_null(scene);
	obs_scene_add(scene, ticker);
	obs_scene_add(scene, slow);
	obs_scene_add(scene, gpu);
	obs_set_output_source(0, obs_scene_get_source(scene));

	source_profiler_enable(true);
	wait_frames(FRAMES);

	/* The sources go first: their totals stay with their plugins. */
	obs_set_output_source(0, NULL);
	obs_scene_release(scene);
	obs_wait_for_destroy_queue();
	obs_source_release(gpu);
	obs_source_release(slow);
	obs_source_release(ticker);
	obs_wait_for_destroy_queue();
	obs_shutdown();

	pthread_mutex_lock(&lines_mutex);
	char got[sizeof(lines)];
	snprintf(got, sizeof(got), "%s", lines);
	pthread_mutex_unlock(&lines_mutex);
	fprintf(stderr, "%s", got);

	const char *header = strstr(got, HEADER);
	assert_non_null(header);
	assert_true(header == got);
	assert_non_null(strstr(header, " profiled frames (CPU time)\n"));

	/* The stub's line comes first: the highest render time. */
	const char *stub = strstr(got, STUB_LINE);
	const char *core = strstr(got, CORE_LINE);
	assert_non_null(stub);
	assert_non_null(core);
	assert_true(stub < core);

	/* Its 45 ms renders are over the 33.3 ms limit. */
	assert_true(number_after(stub, "(max ") >= 45.0);
	long stub_late = late_frames(stub);
	assert_true(stub_late >= 1);
	/* The scene and the ticker are core and quick: the stub's time is not
	 * counted for core. Compared with the stub, not with fixed limits: a
	 * slow host or valgrind can make one core render take longer than a
	 * frame (#6008). */
	assert_true(number_after(core, "render ") * 4.0 < number_after(stub, "render "));
	assert_true(late_frames(core) < stub_late);

	/* GPU memory (#6087): the GPU source's 64 x 64 RGBA texture and more,
	 * all freed when it was destroyed; core never reports not freed. */
	const char *stub_end = strchr(stub, '\n');
	const char *gpu_part = strstr(stub, ", gpu memory: peak ");
	assert_true(gpu_part && gpu_part < stub_end);
	assert_true(number_after(gpu_part, ", gpu memory: peak ") >= 0.01);
	assert_null(strstr(got, "not freed"));
}

int main(void)
{
	base_set_log_handler(log_handler, NULL);
	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0)
		return 1;
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(shutdown_writes_the_plugin_totals),
	};
	int failed = cmocka_run_group_tests(tests, NULL, NULL);
	base_set_log_handler(NULL, NULL);
	os_event_destroy(tick_event);
	return failed;
}
