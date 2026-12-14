/* Drive the production tick with a delayed XFixes transport (#6567). */
#include "plugins/linux-capture/build/linux-capture-nix.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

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

#define obs_source_showing(source) visible
#define xcb_poll_for_event(conn) NULL
#define xcb_xcursor_update(conn, cursor) fail()
#define xcb_xfixes_get_cursor_image_unchecked(conn) request_cursor()
#define xcb_poll_for_reply(conn, sequence, reply, error) poll_cursor(sequence, reply)
#define xcb_flush(conn) flush_cursor()
#define xcb_discard_reply(conn, sequence) discard_cursor(sequence)
#define xcb_xcursor_update_reply upload_cursor
#define obs_enter_graphics() (entries++, graphics = true)
#define obs_leave_graphics() (graphics = false)
#include "plugins/linux-capture/xcomposite-input.c.h"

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
	pthread_mutex_destroy(&s.lock);
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(delayed_cursor)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
