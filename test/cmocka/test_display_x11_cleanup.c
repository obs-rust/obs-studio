/* A closed display gives back what it made on X11 (#8041): its EGL surface,
 * its child window and that window's colormap.
 *
 * A draw callback reads the three while the display draws. After the display
 * is destroyed, EGL and the X server are asked for each of them. The server is
 * asked on a connection of the test's own, so a request that OBS has only
 * buffered does not count.
 *
 * Every display has a parent window made by the test, as a Qt window is for
 * OBS. Needs an X display (run under xvfb-run) and skips without one. */
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <cmocka.h>

#include <X11/Xlib.h>
#include <X11/Xlib-xcb.h>
#include <glad/glad_egl.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/platform.h>
#include <util/threading.h>

#define LIMIT_MS 10000

static bool obs_up;
static Display *xdisplay;
static xcb_connection_t *conn;
static os_event_t *drawn;

struct made {
	EGLDisplay display;
	EGLSurface surface;
	xcb_window_t window;
	xcb_colormap_t colormap;
};

static struct made seen;

/* On the graphics thread, with the display's surface current. */
static void draw(void *unused, uint32_t cx, uint32_t cy)
{
	UNUSED_PARAMETER(unused);
	UNUSED_PARAMETER(cx);
	UNUSED_PARAMETER(cy);
	seen.display = eglGetCurrentDisplay();
	seen.surface = eglGetCurrentSurface(EGL_DRAW);
	os_event_signal(drawn);
}

static volatile long error_lines;

static void count_errors(int level, const char *format, va_list args, void *unused)
{
	UNUSED_PARAMETER(unused);
	if (level > LOG_ERROR)
		return;
	os_atomic_inc_long(&error_lines);
	vfprintf(stderr, format, args);
	fputc('\n', stderr);
}

static xcb_window_t make_parent(void)
{
	Window parent = XCreateSimpleWindow(xdisplay, DefaultRootWindow(xdisplay), 0, 0, 64, 64, 0, 0, 0);
	XSync(xdisplay, False);
	return (xcb_window_t)parent;
}

static void destroy_parent(xcb_window_t parent)
{
	XDestroyWindow(xdisplay, parent);
	XSync(xdisplay, False);
}

static obs_display_t *create(xcb_window_t parent)
{
	struct gs_init_data data = {0};
	data.window.id = parent;
	data.window.display = obs_get_nix_platform_display();
	data.cx = 64;
	data.cy = 64;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;
	return obs_display_create(&data, 0);
}

static unsigned children_of(xcb_window_t parent, xcb_window_t *first)
{
	xcb_query_tree_reply_t *tree = xcb_query_tree_reply(conn, xcb_query_tree(conn, parent), NULL);
	assert_non_null(tree);
	unsigned count = tree->children_len;
	if (first && count)
		*first = xcb_query_tree_children(tree)[0];
	free(tree);
	return count;
}

static bool window_exists(xcb_window_t window)
{
	xcb_get_window_attributes_reply_t *reply =
		xcb_get_window_attributes_reply(conn, xcb_get_window_attributes(conn, window), NULL);
	bool exists = reply != NULL;
	free(reply);
	return exists;
}

static bool colormap_exists(xcb_colormap_t colormap)
{
	const uint32_t pixel = 0;
	xcb_query_colors_reply_t *reply =
		xcb_query_colors_reply(conn, xcb_query_colors(conn, colormap, 1, &pixel), NULL);
	bool exists = reply != NULL;
	free(reply);
	return exists;
}

static bool surface_exists(const struct made *made)
{
	EGLint width;
	obs_enter_graphics();
	bool exists = eglQuerySurface(made->display, made->surface, EGL_WIDTH, &width) == EGL_TRUE;
	obs_leave_graphics();
	return exists;
}

/* What the one display on this parent made. */
static struct made draw_once(obs_display_t *display, xcb_window_t parent)
{
	os_event_reset(drawn);
	obs_display_add_draw_callback(display, draw, NULL);
	assert_int_equal(os_event_timedwait(drawn, LIMIT_MS), 0);
	obs_display_remove_draw_callback(display, draw, NULL);

	struct made made = seen;
	assert_int_equal(children_of(parent, &made.window), 1);
	xcb_get_window_attributes_reply_t *attributes =
		xcb_get_window_attributes_reply(conn, xcb_get_window_attributes(conn, made.window), NULL);
	assert_non_null(attributes);
	made.colormap = attributes->colormap;
	free(attributes);

	assert_true(surface_exists(&made));
	assert_true(colormap_exists(made.colormap));
	return made;
}

/* The server handles the requests of OBS's connection on its own time. */
static void assert_gone(bool (*exists)(uint32_t id), uint32_t id)
{
	for (int i = 0; exists(id); i++) {
		assert_true(i < 200);
		os_sleep_ms(5);
	}
}

#define REQUIRE_VIDEO()                                                                  \
	do {                                                                             \
		if (!obs_up) {                                                           \
			fprintf(stderr, "skipped: no video (no X display or no GL)\n"); \
			skip();                                                          \
		}                                                                        \
	} while (0)

static void a_closed_display_leaves_nothing(void **state)
{
	UNUSED_PARAMETER(state);
	REQUIRE_VIDEO();
	xcb_window_t parent = make_parent();
	obs_display_t *display = create(parent);
	assert_non_null(display);
	struct made made = draw_once(display, parent);

	obs_display_destroy(display);
	bool surface = surface_exists(&made);
	assert_gone(window_exists, made.window);
	assert_gone(colormap_exists, made.colormap);
	assert_false(surface);
	destroy_parent(parent);
}

/* Qt can take the window away first. */
static void a_display_without_its_parent_leaves_nothing(void **state)
{
	UNUSED_PARAMETER(state);
	REQUIRE_VIDEO();
	xcb_window_t parent = make_parent();
	obs_display_t *display = create(parent);
	assert_non_null(display);
	struct made made = draw_once(display, parent);
	/* A frame in a window that is gone is not what this is about. */
	obs_display_set_enabled(display, false);
	obs_enter_graphics();
	destroy_parent(parent);
	obs_leave_graphics();
	assert_false(window_exists(made.window));

	os_atomic_set_long(&error_lines, 0);
	obs_display_destroy(display);
	bool surface = surface_exists(&made);
	assert_gone(colormap_exists, made.colormap);
	assert_false(surface);

	/* The next display draws, and no X error was logged up to then. */
	parent = make_parent();
	display = create(parent);
	assert_non_null(display);
	draw_once(display, parent);
	obs_display_destroy(display);
	destroy_parent(parent);
	assert_int_equal(os_atomic_load_long(&error_lines), 0);
}

static void a_display_that_is_made_again_has_one_window(void **state)
{
	UNUSED_PARAMETER(state);
	REQUIRE_VIDEO();
	xcb_window_t parent = make_parent();
	for (int i = 0; i < 100; i++) {
		obs_display_t *display = create(parent);
		assert_non_null(display);
		if (i % 20 == 0)
			draw_once(display, parent);
		obs_display_destroy(display);
	}
	obs_display_t *display = create(parent);
	assert_non_null(display);
	draw_once(display, parent);
	obs_display_destroy(display);
	destroy_parent(parent);
}

static int group_setup(void **state)
{
	UNUSED_PARAMETER(state);
	if (os_event_init(&drawn, OS_EVENT_TYPE_MANUAL) != 0)
		return -1;
	xdisplay = XOpenDisplay(NULL);
	if (!xdisplay)
		return 0;
	conn = XGetXCBConnection(xdisplay);
	if (!gladLoadEGL() || !obs_startup("en-US", NULL, NULL))
		return 0;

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
		.scale_type = OBS_SCALE_BICUBIC,
	};
	if (obs_reset_video(&ovi) != OBS_VIDEO_SUCCESS) {
		obs_shutdown();
		return 0;
	}
	base_set_log_handler(count_errors, NULL);
	obs_up = true;
	return 0;
}

static int group_teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_initialized())
		obs_shutdown();
	if (xdisplay)
		XCloseDisplay(xdisplay);
	os_event_destroy(drawn);
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(a_closed_display_leaves_nothing),
		cmocka_unit_test(a_display_without_its_parent_leaves_nothing),
		cmocka_unit_test(a_display_that_is_made_again_has_one_window),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
