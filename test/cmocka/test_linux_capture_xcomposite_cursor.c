/* Drive the production tick with a delayed XFixes transport (#6567). */
#include "plugins/linux-capture/build/linux-capture-nix.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

static void (*before_graphics)(void);
static unsigned requests, flushes, discards, uploads, entries;
static unsigned draws, frames, late_polls;
static int origin;
static int16_t root_x = 5;
static bool rendering, pass, texture_failed;
static bool graphics, ready, failed, visible = true;

const char *obs_module_text(const char *key)
{
	return key;
}

static xcb_xfixes_get_cursor_image_cookie_t request_cursor(void)
{
	assert_false(graphics);
	return (xcb_xfixes_get_cursor_image_cookie_t){++requests};
}

static int poll_cursor(unsigned sequence, void **reply)
{
	if (graphics) {
		assert_true(rendering);
		late_polls++;
	}
	assert_int_equal(sequence, requests);
	if (!ready)
		return 0;
	ready = false;
	xcb_xfixes_get_cursor_image_reply_t *sample = failed ? NULL : calloc(1, sizeof(*sample));
	if (sample) {
		sample->x = root_x;
		sample->y = 10;
		sample->xhot = 2;
		sample->yhot = 3;
	}
	*reply = sample;
	return 1;
}

static int flush_cursor(void)
{
	assert_false(graphics);
	flushes++;
	return 1;
}

static void upload_cursor(xcb_xcursor_t *cursor, xcb_xfixes_get_cursor_image_reply_t *reply)
{
	assert_true(graphics);
	assert_non_null(reply);
	// Reuse the serial-zero texture and exercise the actual hotspot math.
	cursor->tex = (gs_texture_t *)cursor;
	xcb_xcursor_update_reply(cursor, reply);
	uploads++;
}

static void discard_cursor(unsigned sequence)
{
	assert_int_equal(sequence, requests);
	discards++;
}

static void enter_graphics(void)
{
	if (before_graphics)
		before_graphics();
	entries++;
	graphics = true;
}

static xcb_get_window_attributes_reply_t *attributes(void)
{
	xcb_get_window_attributes_reply_t *attr = calloc(1, sizeof(*attr));
	attr->map_state = XCB_MAP_STATE_VIEWABLE;
	return attr;
}

static xcb_get_geometry_reply_t *geometry(void)
{
	xcb_get_geometry_reply_t *geom = calloc(1, sizeof(*geom));
	geom->width = geom->height = 20;
	return geom;
}

#define xcb_get_window_attributes(conn, win) ((void)(conn), (xcb_get_window_attributes_cookie_t){win})
#define xcb_get_window_attributes_reply(conn, cookie, err) ((void)(cookie), attributes())
#define xcb_change_window_attributes(conn, win, key, vals) ((void)(conn), (void)(win), (void)(vals))
#define xcb_composite_redirect_window(conn, win, mode) ((void)0)
#define xcb_composite_unredirect_window(conn, win, mode) ((void)0)
#define xcb_get_geometry(conn, win) ((void)(conn), (xcb_get_geometry_cookie_t){win})
#define xcb_get_geometry_reply(conn, cookie, err) ((void)(cookie), geometry())
#define xcb_generate_id(conn) 1
#define xcb_composite_name_window_pixmap_checked(conn, win, pixmap) ((xcb_void_cookie_t){1})
#define xcb_request_check(conn, cookie) ((void)(cookie), NULL)
#define XFreePixmap(display, pixmap) ((void)(display))
#define gs_texture_create_from_pixmap(...) (texture_failed ? NULL : (gs_texture_t *)&frames)
#define gs_texture_destroy(texture) ((void)0)
#define xcb_xcursor_offset_win(conn, cursor, win) xcb_xcursor_offset(cursor, origin, origin)
#define obs_get_base_effect(type) NULL
#define gs_effect_get_param_by_name(effect, name) ((void)(effect), NULL)
#define gs_effect_set_texture(image, texture) ((void)(image))
#define gs_effect_loop(effect, technique) (pass = !pass)
#define gs_draw_sprite_subregion(...) frames++
#define xcb_xcursor_render(cursor) draws++
#define obs_source_showing(source) visible
#define xcb_poll_for_event(conn) NULL
#define xcb_xcursor_update(conn, cursor) fail()
#define xcb_xfixes_get_cursor_image_unchecked(conn) request_cursor()
#define xcb_poll_for_reply(conn, sequence, reply, error) poll_cursor(sequence, reply)
#define xcb_flush(conn) flush_cursor()
#define xcb_discard_reply(conn, sequence) discard_cursor(sequence)
#define xcb_xcursor_update_reply upload_cursor
#define obs_enter_graphics() enter_graphics()
#define obs_leave_graphics() (graphics = false)
#include "plugins/linux-capture/xcomposite-input.c.h"

static struct xcompcap *reconfigured;

static void replace_pixmap(void)
{
	assert_int_equal(pthread_mutex_trylock(&reconfigured->lock), 0);
	reconfigured->gltex = NULL;
	xcomp_cleanup_pixmap(NULL, reconfigured);
	xcomp_presence_invalidate(&reconfigured->presence);
	pthread_mutex_unlock(&reconfigured->lock);
}

static void delayed_cursor(void **state)
{
	(void)state;
	xcomp_conn = (xcb_connection_t *)&requests;
	xcb_xcursor_t cursor = {.x = -1};
	struct xcompcap s = {
		.lock = PTHREAD_MUTEX_INITIALIZER,
		.cursor = &cursor,
		.show_cursor = true,
		.cursor_outside = true,
		.gltex = (gs_texture_t *)&cursor,
		.width = 20,
		.height = 20,
	};
	xcomp_presence_set(&s.presence, true);
	xcompcap_video_tick(&s, 0.01f);
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(requests, 1);
	assert_int_equal(entries, 0);
	assert_true(s.cursor_outside);

	ready = true;
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(uploads, 1);
	assert_false(s.cursor_outside);
	assert_int_equal(requests, 2);
	assert_false(graphics);

	ready = failed = true;
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(entries, 1);
	assert_int_equal(uploads, 1);
	assert_int_equal(cursor.x, 5);
	assert_int_equal(requests, 3);
	assert_int_equal(flushes, requests);

	visible = false;
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(discards, 1);
	visible = true;
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(requests, 4);
	s.show_cursor = false;
	xcompcap_video_tick(&s, 0.01f);
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(discards, 2);
	assert_int_equal(requests, 4);
	assert_int_equal(entries, 1);

	/* If event processing brought in the new reply, use it this tick. */
	s.show_cursor = true;
	failed = false;
	ready = true;
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(requests, 5);
	assert_int_equal(uploads, 2);
	assert_int_equal(entries, 2);
	assert_false(s.cursor_outside);

	/* Pixmap teardown retires an outstanding request exactly once. */
	xcompcap_video_tick(&s, 0.01f);
	assert_int_equal(requests, 6);
	/* Reconfigure after polling but before the tick takes graphics. The
	 * completed sample and the new request both belong to the old pixmap. */
	ready = true;
	reconfigured = &s;
	before_graphics = replace_pixmap;
	xcompcap_video_tick(&s, 0.01f);
	before_graphics = NULL;
	reconfigured = NULL;
	assert_int_equal(requests, 7);
	assert_int_equal(uploads, 2);
	assert_false(graphics);
	xcomp_cleanup_pixmap(NULL, &s);
	assert_int_equal(discards, 3);
	assert_true(s.cursor_outside);
	pthread_mutex_destroy(&s.lock);
}

static void draw(struct xcompcap *s)
{
	graphics = rendering = true;
	xcompcap_video_render(s, NULL);
	graphics = rendering = false;
}

static struct xcompcap capture;
static xcb_xcursor_t pointer;

static int setup(void **state)
{
	(void)state;
	xcomp_conn = (xcb_connection_t *)&requests;
	requests = flushes = discards = uploads = draws = frames = late_polls = 0;
	ready = failed = texture_failed = false;
	origin = 0;
	root_x = 10;
	pointer = (xcb_xcursor_t){0};
	capture = (struct xcompcap){
		.win = 1,
		.windowName = "1\r\nname\r\nclass",
		.window_hooked = true,
		.cursor = &pointer,
		.show_cursor = true,
		.cursor_outside = true,
		.gltex = (gs_texture_t *)&frames,
		.width = 20,
		.height = 20,
	};
	pthread_mutex_init(&capture.lock, NULL);
	xcomp_presence_set(&capture.presence, true);
	watcher_register(xcomp_conn, &capture);
	return 0;
}

static int teardown(void **state)
{
	(void)state;
	watcher_unregister(xcomp_conn, &capture);
	watcher_unload();
	xcomp_cleanup_pixmap(NULL, &capture);
	pthread_mutex_destroy(&capture.lock);
	return 0;
}

static void rebuild(void)
{
	capture.window_changed = true;
	xcompcap_video_tick(&capture, 0.01f);
	draw(&capture);
}

static void consecutive_rebuilds(void **state)
{
	(void)state;
	capture.crop_left = 1;
	for (origin = 1; origin <= 4; origin++) {
		ready = true;
		rebuild();
	}
	print_message("frames=%u cursors=%u requests=%u uploads=%u\n", frames, draws, requests, uploads);
	assert_int_equal(frames, 4);
	assert_int_equal(draws, 4);
	assert_int_equal(requests, 4);
	assert_int_equal(uploads, 4);
	assert_int_equal(pointer.x, 5);
	assert_int_equal(pointer.y, 6);
}

static void retained_sample(void **state)
{
	(void)state;
	ready = true;
	xcompcap_video_tick(&capture, 0.01f);
	origin = 12;
	rebuild();
	assert_int_equal(draws, 0);
	origin = 3;
	rebuild();
	assert_int_equal(draws, 1);
	assert_int_equal(pointer.x, 7);
	assert_int_equal(pointer.y, 7);
	assert_float_equal(pointer.x_render, 5.0f, 0.001f);
	assert_float_equal(pointer.y_render, 4.0f, 0.001f);
	assert_int_equal(requests, 2);
	assert_int_equal(uploads, 1);
	ready = true;
	root_x = 14;
	capture.windowName = "2\r\nname\r\nclass";
	rebuild();
	assert_int_equal(capture.win, 2);
	assert_int_equal(draws, 1);
	assert_int_equal(uploads, 1);
	assert_false(capture.cursor_pending);
	assert_int_equal(discards, 1);
}

static void lost_sample(void **state)
{
	(void)state;
	ready = true;
	xcompcap_video_tick(&capture, 0.01f);
	xcb_destroy_notify_event_t event = {.response_type = XCB_DESTROY_NOTIFY, .event = 1};
	watcher_process((xcb_generic_event_t *)&event);
	rebuild();
	assert_int_equal(draws, 0);
	ready = true;
	rebuild();
	assert_int_equal(draws, 1);
	texture_failed = true;
	rebuild();
	assert_false(capture.cursor_pending);
	texture_failed = false;
	rebuild();
	assert_int_equal(draws, 1);
}

static void late_draw(void **state)
{
	(void)state;
	xcompcap_video_tick(&capture, 0.01f);
	ready = true;
	draw(&capture);
	draw(&capture);
	print_message("draws=%u late_polls=%u requests=%u uploads=%u\n", draws, late_polls, requests, uploads);
	assert_int_equal(draws, 2);
	assert_int_equal(uploads, 1);
	assert_false(capture.cursor_pending);
	xcompcap_video_tick(&capture, 0.01f);
	draw(&capture);
	ready = true;
	root_x = 25;
	draw(&capture);
	assert_int_equal(draws, 4);
	assert_int_equal(uploads, 1);
	assert_int_equal(late_polls, 2);
	xcompcap_video_tick(&capture, 0.01f);
	assert_true(capture.cursor_outside);
	root_x = 8;
	ready = true;
	draw(&capture);
	assert_int_equal(draws, 5);
	assert_int_equal(pointer.x, 8);
	assert_int_equal(uploads, 3);
	assert_int_equal(late_polls, 3);
	assert_int_equal(requests, 3);
	assert_int_equal(flushes, 3);
}

static void disconnected(void **state)
{
	(void)state;
	xcompcap_video_tick(&capture, 0.01f);
	assert_true(capture.cursor_pending);
	xcomp_conn = NULL;
	xcomp_cleanup_pixmap(NULL, &capture);
	assert_false(capture.cursor_pending);
	assert_int_equal(discards, 0);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(delayed_cursor),
		cmocka_unit_test_setup_teardown(consecutive_rebuilds, setup, teardown),
		cmocka_unit_test_setup_teardown(retained_sample, setup, teardown),
		cmocka_unit_test_setup_teardown(lost_sample, setup, teardown),
		cmocka_unit_test_setup_teardown(late_draw, setup, teardown),
		cmocka_unit_test_setup_teardown(disconnected, setup, teardown),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
