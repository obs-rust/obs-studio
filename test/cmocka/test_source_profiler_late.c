/* The source profiler's late line (obs-rust/obs-studio#5903, step 1b of
 * #4513): with the profiler on, a source that takes longer than one frame
 * is named in the log with its plugin, by its own render time, so a scene
 * with a slow item names the item and not the scene.
 *
 * Core video runs with the OpenGL module at 30 fps (a limit of 33.3 ms). A
 * scene holds a quick source of this test, which signals each tick, and a
 * source of the late_source_stub module, whose video_render busy-waits for
 * 45 ms. The log handler keeps the late lines.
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

#define TICKER_ID "test_source_profiler_late_ticker"
#define TIMEOUT_MS 5000
/* Frames to wait for a line: the enable applies at the next frame begin, and
 * a sample is collected one frame later. */
#define FRAMES_FOR_A_LINE 8

static int obs_up;
static os_event_t *tick_event;
static obs_module_t *module;
static obs_scene_t *scene;
static obs_source_t *ticker;
static obs_source_t *slow;

static pthread_mutex_t lines_mutex = PTHREAD_MUTEX_INITIALIZER;
static char lines[4096];

static void log_handler(int lvl, const char *msg, va_list args, void *p)
{
	(void)p;
	if (lvl != LOG_WARNING)
		return;
	char line[512];
	va_list copy;
	va_copy(copy, args);
	vsnprintf(line, sizeof(line), msg, copy);
	va_end(copy);
	if (strncmp(line, "Source '", 8) != 0)
		return;
	pthread_mutex_lock(&lines_mutex);
	if (strlen(lines) + strlen(line) + 2 < sizeof(lines)) {
		strcat(lines, line);
		strcat(lines, "\n");
	}
	pthread_mutex_unlock(&lines_mutex);
}

static void take_lines(char *out, size_t size)
{
	pthread_mutex_lock(&lines_mutex);
	snprintf(out, size, "%s", lines);
	lines[0] = 0;
	pthread_mutex_unlock(&lines_mutex);
}

/* ------------------------------------------------------------------------- */
/* the ticker */

static const char *ticker_name(void *type_data)
{
	(void)type_data;
	return "late line ticker";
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

/* ------------------------------------------------------------------------- */
/* cases */

static void off_writes_no_line(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	wait_frames(FRAMES_FOR_A_LINE);
	char got[sizeof(lines)];
	take_lines(got, sizeof(got));
	assert_string_equal(got, "");
}

static void slow_item_is_named_with_its_plugin(void **state)
{
	(void)state;
	if (!obs_up)
		skip();

	source_profiler_enable(true);
	wait_frames(FRAMES_FOR_A_LINE);
	char got[sizeof(lines)];
	take_lines(got, sizeof(got));
	source_profiler_enable(false);
	wait_frames(3);

	const char *prefix = "Source 'late line slow item' (plugin: late_source_stub) took ";
	const char *line = strstr(got, prefix);
	if (!line)
		fprintf(stderr, "lines:\n%s", got);
	assert_non_null(line);

	/* "<ms>.<tenth> ms in video_render (limit 33.3 ms)" */
	char *end = NULL;
	const long ms = strtol(line + strlen(prefix), &end, 10);
	assert_true(ms >= 45);
	assert_true(strncmp(end, ".", 1) == 0);
	assert_non_null(strstr(end, " ms in video_render (limit 33.3 ms)\n"));

	/* The scene's own time is short: it is not named. */
	assert_null(strstr(got, "Source 'late line scene'"));
	/* One line in the window, however many frames were late. */
	assert_null(strstr(line + 1, prefix));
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
		obs_up = 0;
		return 0;
	}

	if (obs_open_module(&module, LATE_STUB_PATH, "") != MODULE_SUCCESS || !obs_init_module(module))
		return -1;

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

	ticker = obs_source_create(TICKER_ID, "late line ticker", NULL, NULL);
	slow = obs_source_create("late_stub_slow", "late line slow item", NULL, NULL);
	scene = obs_scene_create("late line scene");
	if (!ticker || !slow || !scene)
		return -1;
	obs_scene_add(scene, ticker);
	obs_scene_add(scene, slow);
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
		obs_source_release(slow);
		obs_source_release(ticker);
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
		cmocka_unit_test(off_writes_no_line),
		cmocka_unit_test(slow_item_is_named_with_its_plugin),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
