/*
 * Live libobs regression test for #7455: a second canvas (the
 * Portrait/Landscape companion) composites only while something draws it.
 *
 * The frontend draws the companion canvas only from its dock's display, with
 * obs_render_canvas_texture_src_color_only(). When the dock is hidden that
 * display is disabled, but the main preview stays enabled, and before #7455
 * output_frame() kept rendering the companion mix every frame anyway: the
 * idle skip counted enabled displays globally. Now a canvas mix renders only
 * when a draw asked for its texture since its last frame, or an output,
 * callback or pending GPU-encode post holds it.
 *
 * Cases (live OpenGL under X11): hidden dock skips the companion mix while
 * the main mix keeps rendering; showing the dock resumes it on the next
 * ticks and hiding it again skips again; a raw video output on the
 * companion canvas keeps it rendering with the dock hidden.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <cmocka.h>

#ifdef GRAPHICS_MODULE_PATH

#include <X11/Xlib.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/platform.h>
#include <util/threading.h>

#define PROBE_SOURCE_ID "test_canvas_mix_on_demand_probe"
#define RAW_OUTPUT_ID "test_canvas_mix_on_demand_raw_output"
#define WAIT_NS (10ULL * 1000000000ULL)
#define SETTLE_TICKS 3
#define OBSERVE_TICKS 15

struct probe {
	volatile long renders;
};

static bool obs_up;
static Display *xdisplay;
static os_event_t *tick_event;
static volatile long tick_count;

static struct probe main_probe;
static struct probe companion_probe;
static obs_source_t *main_source;
static obs_source_t *companion_source;
static obs_canvas_t *companion;
static obs_display_t *main_display;
static obs_display_t *dock_display;
static volatile long dock_draws;
static volatile long raw_frames;
static obs_output_t *raw_output;

/* ------------------------------------------------------------------------- */
/* Counting probe source: its data is the probe it counts into.             */

static const char *probe_get_name(void *type_data)
{
	(void)type_data;
	return "canvas-mix on-demand probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)source;
	return (void *)(uintptr_t)obs_data_get_int(settings, "probe");
}

static void probe_destroy(void *data)
{
	(void)data;
}

static uint32_t probe_size(void *data)
{
	(void)data;
	return 64;
}

static void probe_video_tick(void *data, float seconds)
{
	(void)seconds;
	if (data == &main_probe) {
		os_atomic_inc_long(&tick_count);
		os_event_signal(tick_event);
	}
}

static void probe_video_render(void *data, gs_effect_t *effect)
{
	(void)effect;
	struct probe *probe = data;
	os_atomic_inc_long(&probe->renders);
}

static void register_probe_source(void)
{
	struct obs_source_info info = {
		.id = PROBE_SOURCE_ID,
		.type = OBS_SOURCE_TYPE_INPUT,
		.output_flags = OBS_SOURCE_VIDEO,
		.get_name = probe_get_name,
		.create = probe_create,
		.destroy = probe_destroy,
		.get_width = probe_size,
		.get_height = probe_size,
		.video_tick = probe_video_tick,
		.video_render = probe_video_render,
	};
	obs_register_source(&info);
}

static obs_source_t *create_probe(const char *name, struct probe *probe)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, "probe", (long long)(uintptr_t)probe);
	obs_source_t *source = obs_source_create_private(PROBE_SOURCE_ID, name, settings);
	obs_data_release(settings);
	return source;
}

/* ------------------------------------------------------------------------- */
/* Live helpers                                                              */

static void wait_ticks(long delta)
{
	const long target = os_atomic_load_long(&tick_count) + delta;
	const uint64_t start = os_gettime_ns();

	while (os_atomic_load_long(&tick_count) < target) {
		if (os_gettime_ns() - start > WAIT_NS) {
			fprintf(stderr, "timed out waiting for %ld video ticks\n", delta);
			fail();
		}
		os_event_timedwait(tick_event, 50);
	}
}

static void wait_counter_advance(volatile long *counter, long min_delta, const char *label)
{
	const long target = os_atomic_load_long(counter) + min_delta;
	const uint64_t start = os_gettime_ns();

	while (os_atomic_load_long(counter) < target) {
		if (os_gettime_ns() - start > WAIT_NS) {
			fprintf(stderr, "timed out waiting for %s to advance by %ld (current=%ld, target=%ld)\n", label,
				min_delta, os_atomic_load_long(counter), target);
			fail();
		}
		os_event_timedwait(tick_event, 50);
	}
}

/* Over OBSERVE_TICKS ticks after a settle, the main mix keeps rendering and
 * the companion mix renders `companion_renders` (true: at least once a tick
 * on average, false: never). */
static void observe(const char *phase, bool companion_renders)
{
	wait_ticks(SETTLE_TICKS);

	const long ticks_before = os_atomic_load_long(&tick_count);
	const long main_before = os_atomic_load_long(&main_probe.renders);
	const long companion_before = os_atomic_load_long(&companion_probe.renders);

	wait_ticks(OBSERVE_TICKS);

	const long ticks = os_atomic_load_long(&tick_count) - ticks_before;
	const long main_renders = os_atomic_load_long(&main_probe.renders) - main_before;
	const long companion_renders_seen = os_atomic_load_long(&companion_probe.renders) - companion_before;

	if (main_renders < OBSERVE_TICKS / 2) {
		fprintf(stderr, "%s: main mix rendered %ld times across %ld ticks\n", phase, main_renders, ticks);
		fail();
	}
	if (companion_renders && companion_renders_seen < OBSERVE_TICKS / 2) {
		fprintf(stderr, "%s: companion mix rendered %ld times across %ld ticks, expected every tick\n", phase,
			companion_renders_seen, ticks);
		fail();
	}
	if (!companion_renders && companion_renders_seen != 0) {
		fprintf(stderr, "%s: companion mix rendered %ld times across %ld ticks, expected none\n", phase,
			companion_renders_seen, ticks);
		fail();
	}
}

static obs_display_t *create_x11_display(void)
{
	struct gs_init_data data = {0};
	data.window.id = (uint32_t)DefaultRootWindow(xdisplay);
	data.window.display = obs_get_nix_platform_display();
	data.cx = 64;
	data.cy = 64;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;
	return obs_display_create(&data, 0);
}

/* The dock's draw callback, as OBSBasic::RenderPortraitPreview draws it. */
static void draw_dock(void *param, uint32_t cx, uint32_t cy)
{
	(void)param;
	(void)cx;
	(void)cy;
	os_atomic_inc_long(&dock_draws);
	obs_render_canvas_texture_src_color_only(companion);
}

/* A raw video output, as a recording of the companion canvas would be. */
static const char *raw_output_get_name(void *type_data)
{
	(void)type_data;
	return "canvas-mix on-demand raw output";
}

static void *raw_output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void raw_output_destroy(void *data)
{
	(void)data;
}

static bool raw_output_start(void *data)
{
	return obs_output_begin_data_capture(data, 0);
}

static void raw_output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture(data);
}

static void raw_output_video(void *data, struct video_data *frame)
{
	(void)data;
	(void)frame;
	os_atomic_inc_long(&raw_frames);
}

static void register_raw_output(void)
{
	struct obs_output_info info = {
		.id = RAW_OUTPUT_ID,
		.flags = OBS_OUTPUT_VIDEO,
		.get_name = raw_output_get_name,
		.create = raw_output_create,
		.destroy = raw_output_destroy,
		.start = raw_output_start,
		.stop = raw_output_stop,
		.raw_video = raw_output_video,
	};
	obs_register_output(&info);
}

/* Main preview shown, companion dock created and then hidden. */
static void open_displays(void)
{
	main_display = create_x11_display();
	assert_non_null(main_display);
	dock_display = create_x11_display();
	assert_non_null(dock_display);
	obs_display_add_draw_callback(dock_display, draw_dock, NULL);
	wait_counter_advance(&dock_draws, 2, "dock draws");
	obs_display_set_enabled(dock_display, false);
}

#define REQUIRE_VIDEO()                                                                  \
	do {                                                                             \
		if (!obs_up) {                                                           \
			fprintf(stderr, "skipped: no video (no X display or no GL)\n"); \
			skip();                                                          \
		}                                                                        \
	} while (0)

/* ------------------------------------------------------------------------- */
/* Cases                                                                     */

static void test_hidden_dock_skips_companion_mix(void **state)
{
	(void)state;
	REQUIRE_VIDEO();
	open_displays();

	observe("dock hidden, main preview shown", false);
}

static void test_shown_dock_renders_companion_mix(void **state)
{
	(void)state;
	REQUIRE_VIDEO();
	open_displays();
	observe("dock hidden", false);

	obs_display_set_enabled(dock_display, true);
	wait_counter_advance(&companion_probe.renders, 2, "companion renders (dock shown)");
	observe("dock shown", true);

	obs_display_set_enabled(dock_display, false);
	observe("dock hidden again", false);
}

static void test_raw_output_keeps_companion_mix(void **state)
{
	(void)state;
	REQUIRE_VIDEO();
	open_displays();
	observe("before the companion output", false);

	video_t *video = obs_canvas_get_video(companion);
	assert_non_null(video);
	raw_output = obs_output_create(RAW_OUTPUT_ID, "companion recording", NULL, NULL);
	assert_non_null(raw_output);
	obs_output_set_media(raw_output, video, obs_get_audio());
	assert_true(obs_output_start(raw_output));
	wait_counter_advance(&raw_frames, 3, "companion raw frames");
	observe("companion output active, dock hidden", true);

	obs_output_stop(raw_output);
	const uint64_t start = os_gettime_ns();
	while (obs_output_active(raw_output)) {
		if (os_gettime_ns() - start > WAIT_NS) {
			fprintf(stderr, "timed out waiting for the raw output to stop\n");
			fail();
		}
		os_sleep_ms(10);
	}
	observe("companion output stopped", false);
}

static int case_teardown(void **state)
{
	(void)state;
	if (raw_output) {
		if (obs_output_active(raw_output))
			obs_output_force_stop(raw_output);
		obs_output_release(raw_output);
		raw_output = NULL;
	}
	if (dock_display) {
		obs_display_destroy(dock_display);
		dock_display = NULL;
	}
	if (main_display) {
		obs_display_destroy(main_display);
		main_display = NULL;
	}
	return 0;
}

static int group_setup(void **state)
{
	(void)state;
	if (os_event_init(&tick_event, OS_EVENT_TYPE_AUTO) != 0)
		return -1;

	xdisplay = XOpenDisplay(NULL);
	if (!xdisplay) {
		fprintf(stderr, "skipped: no X display\n");
		return 0;
	}
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed\n");
		return 0;
	}

	struct obs_video_info ovi = {
		.graphics_module = GRAPHICS_MODULE_PATH,
		.fps_num = 60,
		.fps_den = 1,
		.base_width = 64,
		.base_height = 64,
		.output_width = 64,
		.output_height = 64,
		.output_format = VIDEO_FORMAT_NV12,
		.colorspace = VIDEO_CS_709,
		.range = VIDEO_RANGE_PARTIAL,
		.gpu_conversion = true,
		.scale_type = OBS_SCALE_BICUBIC,
	};
	int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}

	register_probe_source();
	register_raw_output();
	main_source = create_probe("main probe", &main_probe);
	companion_source = create_probe("companion probe", &companion_probe);
	if (!main_source || !companion_source)
		return -1;
	obs_set_output_source(0, main_source);

	/* The companion canvas as the frontend creates it (ACTIVATE | SCENE_REF,
	 * OBSBasic_Canvases.cpp.hpp). */
	companion = obs_canvas_create("companion", &ovi, ACTIVATE | SCENE_REF);
	if (!companion)
		return -1;
	obs_canvas_set_channel(companion, 0, companion_source);

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (companion) {
		obs_canvas_set_channel(companion, 0, NULL);
		obs_canvas_remove(companion);
		obs_canvas_release(companion);
		companion = NULL;
	}
	if (main_source) {
		obs_set_output_source(0, NULL);
		obs_source_release(main_source);
		main_source = NULL;
	}
	if (companion_source) {
		obs_source_release(companion_source);
		companion_source = NULL;
	}
	if (obs_initialized())
		obs_shutdown();
	if (xdisplay) {
		XCloseDisplay(xdisplay);
		xdisplay = NULL;
	}
	os_event_destroy(tick_event);
	tick_event = NULL;
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_teardown(test_hidden_dock_skips_companion_mix, case_teardown),
		cmocka_unit_test_teardown(test_shown_dock_renders_companion_mix, case_teardown),
		cmocka_unit_test_teardown(test_raw_output_keeps_companion_mix, case_teardown),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}

#else

static void test_needs_graphics(void **state)
{
	(void)state;
	skip();
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(test_needs_graphics),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}

#endif /* GRAPHICS_MODULE_PATH */
