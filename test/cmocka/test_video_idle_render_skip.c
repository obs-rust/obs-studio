/*
 * Live libobs + pure-C regression tests for idle full-canvas GPU render
 * skipping in libobs/obs-video.c.h (Refs #6559, Refs #6578).
 *
 * When a display lifecycle is active (at least one obs_display has been
 * created), no display is enabled, no raw/GPU video output is active, and no
 * main draw/rendered callbacks are registered, the graphics thread must still
 * tick sources (tick_sources) while skipping render_main_texture() +
 * gs_flush(). Enabling any guard (display, draw callback, rendered callback,
 * or raw video callback) must immediately resume rendering on the next tick.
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

#include <X11/Xlib.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#define PROBE_SOURCE_ID "test_video_idle_render_skip_probe"
#define WAIT_NS (10ULL * 1000000000ULL)
#define SETTLE_TICKS 3
#define IDLE_OBSERVE_TICKS 15

static bool obs_up;
static Display *xdisplay;
static obs_source_t *probe_source;
static os_event_t *tick_event;
static obs_display_t *active_disp1;
static obs_display_t *active_disp2;

static volatile long tick_count;
static volatile long render_count;
static volatile long draw_cb_count;
static volatile long rendered_cb_count;
static volatile long rendered_cb_nonnull_tex;
static volatile long raw_frame_count;

/* ------------------------------------------------------------------------- */
/* Counting probe source                                                     */

static const char *probe_get_name(void *type_data)
{
	(void)type_data;
	return "idle-render-skip probe";
}

static void *probe_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	return source;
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
	(void)data;
	(void)seconds;
	os_atomic_inc_long(&tick_count);
	os_event_signal(tick_event);
}

static void probe_video_render(void *data, gs_effect_t *effect)
{
	(void)data;
	(void)effect;
	os_atomic_inc_long(&render_count);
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

/* ------------------------------------------------------------------------- */
/* Helpers                                                                   */

static void wait_ticks(long delta)
{
	const long target = os_atomic_load_long(&tick_count) + delta;
	const uint64_t start = os_gettime_ns();

	while (os_atomic_load_long(&tick_count) < target) {
		if (os_gettime_ns() - start > WAIT_NS) {
			fprintf(stderr, "timed out waiting for %ld video ticks (current=%ld, target=%ld)\n", delta,
				os_atomic_load_long(&tick_count), target);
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
			fprintf(stderr, "timed out waiting for %s to advance by %ld (current=%ld, target=%ld)\n",
				label, min_delta, os_atomic_load_long(counter), target);
			fail();
		}
		os_event_timedwait(tick_event, 50);
	}
}

static void assert_no_renders_during_idle(const char *phase)
{
	/* Let any in-flight frame from before the transition finish. */
	wait_ticks(SETTLE_TICKS);

	const long ticks_before = os_atomic_load_long(&tick_count);
	const long renders_before = os_atomic_load_long(&render_count);

	wait_ticks(IDLE_OBSERVE_TICKS);

	const long ticks_delta = os_atomic_load_long(&tick_count) - ticks_before;
	const long renders_delta = os_atomic_load_long(&render_count) - renders_before;

	if (ticks_delta < IDLE_OBSERVE_TICKS) {
		fprintf(stderr, "%s: expected >= %d ticks, got %ld\n", phase, IDLE_OBSERVE_TICKS, ticks_delta);
		fail();
	}
	if (renders_delta != 0) {
		fprintf(stderr, "%s: expected 0 renders while idle across %ld ticks, got %ld\n", phase, ticks_delta,
			renders_delta);
		fail();
	}
}

static obs_display_t *create_x11_display(uint32_t cx, uint32_t cy)
{
	struct gs_init_data data = {0};
	data.window.id = (uint32_t)DefaultRootWindow(xdisplay);
	data.window.display = obs_get_nix_platform_display();
	data.cx = cx;
	data.cy = cy;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;
	return obs_display_create(&data, 0);
}

static void on_main_draw(void *param, uint32_t cx, uint32_t cy)
{
	(void)param;
	(void)cx;
	(void)cy;
	os_atomic_inc_long(&draw_cb_count);
}

static void on_main_rendered(void *param)
{
	(void)param;
	os_atomic_inc_long(&rendered_cb_count);
	if (obs_get_main_texture() != NULL)
		os_atomic_inc_long(&rendered_cb_nonnull_tex);
}

static void on_raw_video(void *param, struct video_data *frame)
{
	(void)param;
	(void)frame;
	os_atomic_inc_long(&raw_frame_count);
}

#define REQUIRE_VIDEO()                                                                  \
	do {                                                                             \
		if (!obs_up) {                                                           \
			fprintf(stderr, "skipped: no video (no X display or no GL)\n"); \
			skip();                                                          \
		}                                                                        \
	} while (0)

/* ------------------------------------------------------------------------- */
/* Live OpenGL libobs tests                                                  */

/* Disabled display skips full-canvas rendering while tick_sources keeps
 * running; a second enabled display forces rendering immediately. */
static void test_live_disabled_vs_enabled_displays(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	active_disp1 = create_x11_display(64, 64);
	assert_non_null(active_disp1);

	/* Active display renders normally. */
	wait_counter_advance(&render_count, 2, "render_count (disp1 enabled)");

	/* Disabling the only display must skip idle rendering while ticking. */
	obs_display_set_enabled(active_disp1, false);
	assert_no_renders_during_idle("disp1 disabled");

	/* Adding a second enabled display must immediately force rendering. */
	active_disp2 = create_x11_display(64, 64);
	assert_non_null(active_disp2);
	wait_counter_advance(&render_count, 2, "render_count (disp2 enabled)");

	/* Disabling disp2 returns to idle skip cleanly. */
	obs_display_set_enabled(active_disp2, false);
	assert_no_renders_during_idle("disp1+disp2 disabled");

	/* Destroying displays (e.g. X11 minimize-to-tray) stays in idle skip. */
	obs_display_destroy(active_disp2);
	active_disp2 = NULL;
	obs_display_destroy(active_disp1);
	active_disp1 = NULL;
	assert_no_renders_during_idle("displays destroyed after display-managed");
}

/* Main draw and rendered callbacks force full rendering while idle, and
 * removing them restores idle skip immediately. */
static void test_live_callbacks_force_render(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	active_disp1 = create_x11_display(64, 64);
	assert_non_null(active_disp1);
	obs_display_set_enabled(active_disp1, false);
	assert_no_renders_during_idle("before callbacks");

	/* draw_callbacks guard */
	const long draws_before = os_atomic_load_long(&draw_cb_count);
	const long renders_before_draw = os_atomic_load_long(&render_count);
	obs_add_main_render_callback(on_main_draw, NULL);
	wait_counter_advance(&draw_cb_count, 2, "draw_cb_count");
	assert_true(os_atomic_load_long(&draw_cb_count) >= draws_before + 2);
	assert_true(os_atomic_load_long(&render_count) > renders_before_draw);
	obs_remove_main_render_callback(on_main_draw, NULL);
	assert_no_renders_during_idle("after removing draw callback");

	/* rendered_callbacks guard + obs_get_main_texture() non-NULL */
	const long rendered_before = os_atomic_load_long(&rendered_cb_count);
	const long nonnull_before = os_atomic_load_long(&rendered_cb_nonnull_tex);
	const long renders_before_rendered = os_atomic_load_long(&render_count);
	obs_add_main_rendered_callback(on_main_rendered, NULL);
	wait_counter_advance(&rendered_cb_count, 2, "rendered_cb_count");
	assert_true(os_atomic_load_long(&rendered_cb_count) >= rendered_before + 2);
	assert_true(os_atomic_load_long(&rendered_cb_nonnull_tex) >= nonnull_before + 2);
	assert_true(os_atomic_load_long(&render_count) > renders_before_rendered);
	obs_remove_main_rendered_callback(on_main_rendered, NULL);
	assert_no_renders_during_idle("after removing rendered callback");

	obs_display_destroy(active_disp1);
	active_disp1 = NULL;
}

/* Raw video output callbacks (recording/streaming/virtualcam/raw taps) force
 * full rendering while all displays are disabled, and stopping restores skip. */
static void test_live_raw_video_forces_render(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	active_disp1 = create_x11_display(64, 64);
	assert_non_null(active_disp1);
	obs_display_set_enabled(active_disp1, false);
	assert_no_renders_during_idle("before raw video callback");

	const long raw_before = os_atomic_load_long(&raw_frame_count);
	const long renders_before = os_atomic_load_long(&render_count);
	obs_add_raw_video_callback(NULL, on_raw_video, NULL);
	wait_counter_advance(&raw_frame_count, 3, "raw_frame_count");
	assert_true(os_atomic_load_long(&raw_frame_count) >= raw_before + 3);
	assert_true(os_atomic_load_long(&render_count) > renders_before);
	obs_remove_raw_video_callback(on_raw_video, NULL);

	/* Must re-enter idle skip cleanly even after vframe_info_buffer was used. */
	assert_no_renders_during_idle("after removing raw video callback");

	obs_display_destroy(active_disp1);
	active_disp1 = NULL;
}

/* Re-enabling a disabled display resumes live rendering immediately. */
static void test_live_idle_active_idle_transition(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	active_disp1 = create_x11_display(64, 64);
	assert_non_null(active_disp1);
	obs_display_set_enabled(active_disp1, false);
	assert_no_renders_during_idle("transition: initial idle");

	obs_display_set_enabled(active_disp1, true);
	wait_counter_advance(&render_count, 2, "transition: resumed active");
	assert_non_null(obs_get_main_texture());

	obs_display_set_enabled(active_disp1, false);
	assert_no_renders_during_idle("transition: back to idle");

	obs_display_destroy(active_disp1);
	active_disp1 = NULL;
}

static int case_teardown(void **state)
{
	(void)state;
	if (obs_up) {
		obs_remove_main_render_callback(on_main_draw, NULL);
		obs_remove_main_rendered_callback(on_main_rendered, NULL);
		obs_remove_raw_video_callback(on_raw_video, NULL);
		if (active_disp2) {
			obs_display_destroy(active_disp2);
			active_disp2 = NULL;
		}
		if (active_disp1) {
			obs_display_destroy(active_disp1);
			active_disp1 = NULL;
		}
	}
	return 0;
}

/* ------------------------------------------------------------------------- */
/* Group setup / teardown                                                    */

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
	probe_source = obs_source_create_private(PROBE_SOURCE_ID, "probe", NULL);
	if (!probe_source) {
		obs_shutdown();
		return -1;
	}
	obs_set_output_source(0, probe_source);

	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	if (probe_source) {
		obs_set_output_source(0, NULL);
		obs_source_release(probe_source);
		probe_source = NULL;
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
		cmocka_unit_test_teardown(test_live_disabled_vs_enabled_displays, case_teardown),
		cmocka_unit_test_teardown(test_live_callbacks_force_render, case_teardown),
		cmocka_unit_test_teardown(test_live_raw_video_forces_render, case_teardown),
		cmocka_unit_test_teardown(test_live_idle_active_idle_transition, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
