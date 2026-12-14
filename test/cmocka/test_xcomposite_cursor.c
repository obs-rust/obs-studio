/* Drive the production tick with a delayed XFixes transport (#6567). */
#include "plugins/linux-capture/build/linux-capture-nix.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

static void (*before_graphics)(void);
static unsigned requests, flushes, discards, uploads, entries;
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
	assert_false(graphics);
	assert_int_equal(sequence, requests);
	if (!ready)
		return 0;
	ready = false;
	*reply = failed ? NULL : calloc(1, sizeof(xcb_xfixes_get_cursor_image_reply_t));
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
	cursor->x = 5;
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

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(delayed_cursor)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
