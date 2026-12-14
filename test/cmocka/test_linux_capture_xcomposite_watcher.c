/* Exercise the XComposite watcher registry with a fake X transport (#6567). */
#include "plugins/linux-capture/build/linux-capture-nix.pch.h"
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

static unsigned queries, subscriptions, releases, redirects, unredirects, events, discards;
static xcb_window_t released, unredirected;

const char *obs_module_text(const char *key)
{
	return key;
}

static xcb_get_window_attributes_reply_t *attributes(xcb_get_window_attributes_cookie_t cookie)
{
	queries++;
	xcb_get_window_attributes_reply_t *reply = calloc(1, sizeof(*reply));
	reply->map_state = cookie.sequence == 3 ? XCB_MAP_STATE_UNMAPPED : XCB_MAP_STATE_VIEWABLE;
	return reply;
}

static void select_events(xcb_window_t win, const uint32_t *mask)
{
	if (*mask) {
		subscriptions++;
	} else {
		releases++;
		released = win;
	}
}

#define xcb_get_window_attributes(conn, win) ((void)(conn), (xcb_get_window_attributes_cookie_t){win})
#define xcb_get_window_attributes_reply(conn, cookie, err) attributes(cookie)
#define xcb_change_window_attributes(conn, win, key, vals) ((void)(conn), select_events(win, vals))
#define xcb_composite_redirect_window(conn, win, mode) redirects++
#define xcb_composite_unredirect_window(conn, win, mode) (unredirected = (win), unredirects++)
#define xcomp_presence_event(state, event) (events++, xcomp_presence_event(state, event))
#define xcb_discard_reply(conn, sequence) discards++
#define obs_enter_graphics() ((void)0)
#define obs_leave_graphics() ((void)0)
#include "plugins/linux-capture/xcomposite-input.c.h"

static void notify(xcb_window_t win, uint8_t type)
{
	union {
		xcb_generic_event_t generic;
		xcb_configure_notify_event_t configure;
		xcb_destroy_notify_event_t destroy;
		xcb_unmap_notify_event_t unmap;
	} ev = {0};
	if (type == XCB_DESTROY_NOTIFY)
		ev.destroy.event = win;
	else if (type == XCB_UNMAP_NOTIFY)
		ev.unmap.event = win;
	else
		ev.configure.event = win;
	ev.generic.response_type = type;
	watcher_process(&ev.generic);
}

static void reconfigure(void **state)
{
	(void)state;
	struct xcompcap *source = bzalloc(sizeof(*source));
	pthread_mutex_init(&source->lock, NULL);
	struct xcompcap peer = {.win = 1};
	source->win = 1;
	watcher_register(NULL, source);
	for (int i = 0; i < 10; i++)
		watcher_register(NULL, source);
	unsigned reload_queries = queries;
	size_t registrations = watcher_registry.num;
	notify(1, XCB_CONFIGURE_NOTIFY);
	unsigned reload_events = events;

	watcher_register(NULL, &peer);
	source->win = 2;
	watcher_register(NULL, source);
	bool queued = source->window_changed;
	source->window_changed = false;
	xcomp_presence_set(&source->presence, true);
	source->cursor_pending = true;
	events = 0;
	notify(1, XCB_UNMAP_NOTIFY);
	notify(1, XCB_CONFIGURE_NOTIFY);
	unsigned old_events = events;
	bool stale = source->window_changed || !source->presence.viewable;
	assert_true(peer.window_changed);
	assert_int_equal(releases, 0);
	assert_int_equal(unredirects, 0);
	watcher_unregister(NULL, &peer);
	xcb_window_t first_release = released;
	assert_int_equal(unredirected, 1);
	notify(2, XCB_CONFIGURE_NOTIFY);
	assert_true(source->window_changed);
	xcomp_conn = (xcb_connection_t *)&discards;
	xcompcap_destroy(source);
	xcomp_conn = NULL;
	unsigned before = events;
	notify(1, XCB_CONFIGURE_NOTIFY);
	notify(2, XCB_CONFIGURE_NOTIFY);
	assert_int_equal(events, before);

	print_message("registrations=%zu queries=%u configure=%u old_events=%u subscriptions=%u remaining=%zu\n",
		      registrations, reload_queries, reload_events, old_events, subscriptions, watcher_registry.num);
	size_t remaining = watcher_registry.num;
	watcher_unload();
	assert_int_equal(registrations, 1);
	assert_int_equal(reload_queries, 1);
	assert_int_equal(reload_events, 1);
	assert_false(queued);
	assert_false(stale);
	assert_int_equal(old_events, 2);
	assert_int_equal(first_release, 1);
	assert_int_equal(released, 2);
	assert_int_equal(subscriptions, 2);
	assert_int_equal(redirects, 2);
	assert_int_equal(releases, 2);
	assert_int_equal(unredirects, 2);
	assert_int_equal(unredirected, 2);
	assert_int_equal(discards, 1);
	assert_int_equal(remaining, 0);
}

static void lost_window(void **state)
{
	(void)state;
	struct xcompcap source = {.win = 1};
	unsigned before = unredirects;
	watcher_register(NULL, &source);
	source.win = 3;
	watcher_register(NULL, &source);
	assert_int_equal(watcher_registry.num, 0);
	assert_int_equal(released, 1);
	assert_int_equal(unredirects, before + 1);
	assert_int_equal(unredirected, 1);
	source.win = 2;
	watcher_register(NULL, &source);
	notify(2, XCB_DESTROY_NOTIFY);
	assert_true(source.window_changed);
	assert_int_equal(watcher_registry.num, 0);
	assert_int_equal(unredirects, before + 1);
	// A new window can reuse the same XID.
	watcher_register(NULL, &source);
	assert_int_equal(watcher_registry.num, 1);
	source.win = XCB_NONE;
	watcher_register(NULL, &source);
	assert_int_equal(watcher_registry.num, 0);
	assert_int_equal(released, 2);
	watcher_unregister(NULL, &source);
	assert_int_equal(unredirects, before + 2);
	assert_int_equal(unredirected, 2);
	watcher_unload();
}

int main(void)
{
	const struct CMUnitTest tests[] = {cmocka_unit_test(reconfigure), cmocka_unit_test(lost_window)};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
