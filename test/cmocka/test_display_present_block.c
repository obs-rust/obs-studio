/*
 * A display whose present blocks must not stall the graphics thread (#7275).
 *
 * A window that the compositor throttles (occluded under XWayland, for one)
 * can make its eglSwapBuffers() block for about a second.
 * render_displays() presents each display on the graphics thread, so that
 * one window held back every program frame.
 *
 * The core runs video on libobs-opengl under an X display. This program
 * defines eglSwapBuffers() (and exports it), so the module's presents come
 * here first; one display's surface is held until the test lets it go, and
 * every swap is then passed on to libEGL. While one is held:
 * - the graphics thread keeps ticking;
 * - a second display keeps drawing and presenting;
 * - the held display takes a resize.
 * After the release the held display draws at the new size and presents
 * again. A display destroyed while its present is held is destroyed once
 * the present returns.
 *
 * It defines eglMakeCurrent() too, to fail a bind on the graphics thread:
 * - if it cannot let a surface go, it presents that frame itself, and hands
 *   the next one over again;
 * - if it cannot take a surface back, the display is not ready and is not
 *   drawn until the bind works.
 *
 * Without an X display, libobs-opengl on EGL or video, the cases skip.
 */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <cmocka.h>
#include "cmocka-compat.h"

#include <dlfcn.h>
#include <X11/Xlib.h>

#include "obs-internal.h"
#include "obs-nix-platform.h"
#include <util/platform.h>
#include <util/threading.h>

#define WAIT_MS 10000
#define HOLD_LIMIT_MS 5000
#define WINDOW_MS 2000

/* EGLBoolean eglSwapBuffers(EGLDisplay, EGLSurface), without EGL's headers. */
typedef unsigned int (*swap_fn)(void *, void *);
__attribute__((visibility("default"))) unsigned int eglSwapBuffers(void *dpy, void *surface);
typedef unsigned int (*make_current_fn)(void *, void *, void *, void *);
__attribute__((visibility("default"))) unsigned int eglMakeCurrent(void *dpy, void *draw, void *read, void *ctx);
typedef void *(*current_surface_fn)(int);
#define EGL_DRAW_SURFACE 0x3059

static bool obs_up;
static Display *xdisplay;

static swap_fn real_swap;
static make_current_fn real_make_current;
static current_surface_fn current_surface;

static pthread_mutex_t swap_mutex = PTHREAD_MUTEX_INITIALIZER;
static void *last_surface;
static void *held_surface;
/* Signalled when a present of the held surface starts. */
static os_event_t *held;
/* Manual: once set, held presents go through. */
static os_event_t *release;

static volatile long ticks;
static volatile long held_presents;
static volatile long other_presents;

/* Both under swap_mutex: the graphics thread cannot bind, or let go of, these. */
static void *unbindable_surface;
static void *stuck_surface;
static pthread_t graphics_thread;
/* The watched surface's swaps, by the thread that made them. */
static void *watched_surface;
static volatile long graphics_swaps;
static volatile long present_thread_swaps;

unsigned int eglSwapBuffers(void *dpy, void *surface)
{
	pthread_mutex_lock(&swap_mutex);
	last_surface = surface;
	const bool hold = surface == held_surface;
	if (surface == watched_surface)
		os_atomic_inc_long(pthread_equal(pthread_self(), graphics_thread) ? &graphics_swaps
										  : &present_thread_swaps);
	pthread_mutex_unlock(&swap_mutex);

	if (hold) {
		os_event_signal(held);
		os_event_timedwait(release, HOLD_LIMIT_MS);
	}

	const unsigned int ret = real_swap(dpy, surface);
	os_atomic_inc_long(hold ? &held_presents : &other_presents);
	return ret;
}

unsigned int eglMakeCurrent(void *dpy, void *draw, void *read, void *ctx)
{
	void *current = current_surface(EGL_DRAW_SURFACE);

	pthread_mutex_lock(&swap_mutex);
	const bool graphics = pthread_equal(pthread_self(), graphics_thread);
	const bool fail_bind = graphics && draw && draw == unbindable_surface;
	const bool fail_release = graphics && ctx && stuck_surface && current == stuck_surface && draw != current;
	pthread_mutex_unlock(&swap_mutex);

	if (fail_bind || fail_release)
		return 0;
	return real_make_current(dpy, draw, read, ctx);
}

static void count_tick(void *param, float seconds)
{
	(void)param;
	(void)seconds;
	pthread_mutex_lock(&swap_mutex);
	graphics_thread = pthread_self();
	pthread_mutex_unlock(&swap_mutex);
	os_atomic_inc_long(&ticks);
}

struct drawn {
	volatile long calls;
	volatile long cx;
	volatile long cy;
};

static void draw(void *param, uint32_t cx, uint32_t cy)
{
	struct drawn *drawn = param;
	os_atomic_set_long(&drawn->cx, (long)cx);
	os_atomic_set_long(&drawn->cy, (long)cy);
	os_atomic_inc_long(&drawn->calls);
}

static void wait_at_least(volatile long *value, long at_least, const char *what)
{
	const uint64_t start = os_gettime_ns();
	while (os_atomic_load_long(value) < at_least) {
		if (os_gettime_ns() - start > WAIT_MS * 1000000ULL) {
			fprintf(stderr, "waited %d ms for %s: %ld of %ld\n", WAIT_MS, what, os_atomic_load_long(value),
				at_least);
			fail();
		}
		os_sleep_ms(10);
	}
}

static obs_display_t *create(uint32_t cx, uint32_t cy)
{
	struct gs_init_data data = {0};
	data.window.id = (uint32_t)DefaultRootWindow(xdisplay);
	data.window.display = obs_get_nix_platform_display();
	data.cx = cx;
	data.cy = cy;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;
	return obs_display_create(&data, 0xff102030);
}

/* Hold the presents of the only display there is. */
static void hold_current_surface(struct drawn *drawn)
{
	wait_at_least(&drawn->calls, 3, "the first presents");
	wait_at_least(&other_presents, 3, "the swaps to go through the test");

	pthread_mutex_lock(&swap_mutex);
	held_surface = last_surface;
	pthread_mutex_unlock(&swap_mutex);

	assert_int_equal(os_event_timedwait(held, WAIT_MS), 0);
}

static void let_go(void)
{
	pthread_mutex_lock(&swap_mutex);
	held_surface = NULL;
	unbindable_surface = NULL;
	stuck_surface = NULL;
	watched_surface = NULL;
	pthread_mutex_unlock(&swap_mutex);
	os_event_signal(release);
}

/* A failed case leaves its present held: the next one starts with none. */
static int case_teardown(void **state)
{
	(void)state;
	let_go();
	return 0;
}

#define REQUIRE_VIDEO()                                                                   \
	do {                                                                              \
		if (!obs_up) {                                                            \
			fprintf(stderr, "skipped: no video (no X display, GL or EGL)\n"); \
			skip();                                                           \
		}                                                                         \
	} while (0)

static void held_present_does_not_stall_the_graphics_thread(void **state)
{
	(void)state;
	REQUIRE_VIDEO();
	os_event_reset(release);

	static struct drawn first, second;
	obs_display_t *slow = create(320, 240);
	assert_non_null(slow);
	obs_display_add_draw_callback(slow, draw, &first);
	hold_current_surface(&first);

	const long ticks_before = os_atomic_load_long(&ticks);
	os_sleep_ms(WINDOW_MS);
	const long ticked = os_atomic_load_long(&ticks) - ticks_before;
	/* 60 at 30 fps; half of that leaves room for a loaded machine. */
	if (ticked < 30) {
		fprintf(stderr, "%ld graphics ticks in %d ms while one present was held\n", ticked, WINDOW_MS);
		fail();
	}

	/* The other display is not held back. */
	const long presents_before = os_atomic_load_long(&other_presents);
	obs_display_t *fast = create(160, 120);
	assert_non_null(fast);
	obs_display_add_draw_callback(fast, draw, &second);
	wait_at_least(&second.calls, 10, "the second display's draws");
	wait_at_least(&other_presents, presents_before + 10, "the second display's presents");

	/* A resize of the held display waits for its present. */
	obs_display_resize(slow, 96, 48);
	os_sleep_ms(100);

	const long calls_before = os_atomic_load_long(&first.calls);
	const long held_before = os_atomic_load_long(&held_presents);
	let_go();
	wait_at_least(&held_presents, held_before + 1, "the held present to return");
	wait_at_least(&first.calls, calls_before + 5, "the released display's draws");
	assert_int_equal(os_atomic_load_long(&first.cx), 96);
	assert_int_equal(os_atomic_load_long(&first.cy), 48);

	obs_display_destroy(slow);
	obs_display_destroy(fast);
}

/* The surface of the only display there is, with its swaps watched. */
static void *watch_current_surface(struct drawn *drawn)
{
	wait_at_least(&drawn->calls, 3, "the first presents");
	wait_at_least(&other_presents, 3, "the swaps to go through the test");

	pthread_mutex_lock(&swap_mutex);
	void *surface = last_surface;
	watched_surface = surface;
	pthread_mutex_unlock(&swap_mutex);
	return surface;
}

static void set_surface(void **which, void *surface)
{
	pthread_mutex_lock(&swap_mutex);
	*which = surface;
	pthread_mutex_unlock(&swap_mutex);
}

static void failed_release_presents_on_the_graphics_thread(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	static struct drawn drawn;
	obs_display_t *display = create(320, 240);
	assert_non_null(display);
	obs_display_add_draw_callback(display, draw, &drawn);
	void *surface = watch_current_surface(&drawn);
	wait_at_least(&present_thread_swaps, 3, "presents off the graphics thread");

	const long inline_before = os_atomic_load_long(&graphics_swaps);
	set_surface(&stuck_surface, surface);
	wait_at_least(&graphics_swaps, inline_before + 5, "presents by the graphics thread");

	/* Once the surface can be let go, it is handed over again. */
	set_surface(&stuck_surface, NULL);
	const long handed_before = os_atomic_load_long(&present_thread_swaps);
	wait_at_least(&present_thread_swaps, handed_before + 5, "presents off the graphics thread again");

	obs_display_destroy(display);
}

static void failed_bind_leaves_the_display_not_ready(void **state)
{
	(void)state;
	REQUIRE_VIDEO();

	static struct drawn drawn;
	obs_display_t *display = create(320, 240);
	assert_non_null(display);
	obs_display_add_draw_callback(display, draw, &drawn);
	void *surface = watch_current_surface(&drawn);
	wait_at_least(&present_thread_swaps, 3, "presents off the graphics thread");

	set_surface(&unbindable_surface, surface);
	/* Let a frame already past the bind finish. */
	os_sleep_ms(200);
	const long calls_before = os_atomic_load_long(&drawn.calls);
	const long ticks_before = os_atomic_load_long(&ticks);
	os_sleep_ms(500);
	assert_int_equal(os_atomic_load_long(&drawn.calls), calls_before);
	assert_true(os_atomic_load_long(&ticks) > ticks_before);

	set_surface(&unbindable_surface, NULL);
	wait_at_least(&drawn.calls, calls_before + 5, "draws once the bind works");

	obs_display_destroy(display);
}

static void *let_go_later(void *unused)
{
	(void)unused;
	os_sleep_ms(300);
	let_go();
	return NULL;
}

static void destroy_waits_for_a_held_present(void **state)
{
	(void)state;
	REQUIRE_VIDEO();
	os_event_reset(release);

	static struct drawn drawn;
	obs_display_t *display = create(320, 240);
	assert_non_null(display);
	obs_display_add_draw_callback(display, draw, &drawn);
	hold_current_surface(&drawn);

	const long held_before = os_atomic_load_long(&held_presents);
	pthread_t thread;
	assert_int_equal(pthread_create(&thread, NULL, let_go_later, NULL), 0);
	obs_display_destroy(display);
	assert_int_equal(pthread_join(thread, NULL), 0);
	assert_int_equal(os_atomic_load_long(&held_presents), held_before + 1);

	/* The graphics thread goes on. */
	const long ticks_before = os_atomic_load_long(&ticks);
	wait_at_least(&ticks, ticks_before + 5, "ticks after the destroy");
}

/* libEGL's own functions, which the ones above pass every call on to. */
static bool find_real_egl(void)
{
	void *egl = dlopen("libEGL.so.1", RTLD_NOW | RTLD_GLOBAL);
	if (!egl)
		return false;
	/* POSIX's way to take a function from dlsym(). */
	*(void **)&real_swap = dlsym(egl, "eglSwapBuffers");
	*(void **)&real_make_current = dlsym(egl, "eglMakeCurrent");
	*(void **)&current_surface = dlsym(egl, "eglGetCurrentSurface");
	return real_swap && real_make_current && current_surface;
}

static int group_setup(void **state)
{
	(void)state;
	if (os_event_init(&held, OS_EVENT_TYPE_AUTO) != 0 || os_event_init(&release, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	if (!find_real_egl()) {
		fprintf(stderr, "skipped: no libEGL\n");
		return 0;
	}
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
		.fps_num = 30,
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
	const int ret = obs_reset_video(&ovi);
	if (ret != OBS_VIDEO_SUCCESS) {
		fprintf(stderr, "skipped: obs_reset_video failed: %d\n", ret);
		obs_shutdown();
		return 0;
	}
	obs_add_tick_callback(count_tick, NULL);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	(void)state;
	/* A failed case leaves a present held: let it go before shutdown. */
	let_go();
	if (obs_initialized())
		obs_shutdown();
	if (xdisplay)
		XCloseDisplay(xdisplay);
	os_event_destroy(held);
	os_event_destroy(release);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test_teardown(held_present_does_not_stall_the_graphics_thread, case_teardown),
		cmocka_unit_test_teardown(destroy_waits_for_a_held_present, case_teardown),
		cmocka_unit_test_teardown(failed_release_presents_on_the_graphics_thread, case_teardown),
		cmocka_unit_test_teardown(failed_bind_leaves_the_display_not_ready, case_teardown),
	};

	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
