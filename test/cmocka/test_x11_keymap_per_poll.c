/* The X11 hotkey poll asks the X server for its key map once per poll
 * (obs-rust/obs-studio#7450).
 *
 * The hotkey thread polls every binding every 25 ms. A QueryKeymap reply
 * holds the state of every keycode, but the X11 platform sent one
 * xcb_query_keymap round trip for each key it was asked about: the four
 * modifiers plus every bound key, each poll, under obs->hotkeys.mutex.
 *
 * The test binds ten hotkeys to ten function keys, starts libobs on X11 and
 * counts libobs's xcb_query_keymap calls over half a second: this
 * executable defines xcb_query_keymap, which the dynamic linker binds
 * libobs's call to, counts and forwards to libxcb's. The hotkey thread
 * waits at least 25 ms between polls, so the count may not exceed the
 * number of polls that fit in the time measured.
 *
 * Needs an X display (xvfb-run is enough); the case skips without one. */

#define _GNU_SOURCE
#include <dlfcn.h>

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>

#include <stdio.h>

#include <X11/Xlib.h>
#include <X11/keysym.h>
#include <xcb/xcb.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/platform.h>
#include <util/threading.h>

#define BINDINGS 10
#define POLL_MS 25
#define MEASURE_MS 500

typedef xcb_query_keymap_cookie_t (*query_keymap_fn)(xcb_connection_t *c);

static query_keymap_fn real_query_keymap;
static volatile long keymap_queries;

/* Binds libobs's call (the dynamic linker looks in the executable first):
 * default visibility, and exported by the graph's link option. */
__attribute__((visibility("default"))) xcb_query_keymap_cookie_t xcb_query_keymap(xcb_connection_t *c)
{
	os_atomic_inc_long(&keymap_queries);
	return real_query_keymap(c);
}

static Display *obs_display;
static bool obs_up;
static obs_hotkey_id ids[BINDINGS];

static void hotkey_callback(void *data, obs_hotkey_id id, obs_hotkey_t *hotkey, bool pressed)
{
	UNUSED_PARAMETER(data);
	UNUSED_PARAMETER(id);
	UNUSED_PARAMETER(hotkey);
	UNUSED_PARAMETER(pressed);
}

static int setup(void **state)
{
	UNUSED_PARAMETER(state);

	real_query_keymap = (query_keymap_fn)dlsym(RTLD_NEXT, "xcb_query_keymap");
	if (!real_query_keymap) {
		fprintf(stderr, "libxcb's xcb_query_keymap not found: cases skip\n");
		return 0;
	}

	XInitThreads();
	obs_display = XOpenDisplay(NULL);
	if (!obs_display) {
		fprintf(stderr, "no X display: cases skip\n");
		return 0;
	}
	obs_set_nix_platform(OBS_NIX_PLATFORM_X11_EGL);
	obs_set_nix_platform_display(obs_display);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "obs_startup failed: cases skip\n");
		return 0;
	}
	obs_up = true;

	for (int i = 0; i < BINDINGS; i++) {
		char name[32];
		snprintf(name, sizeof(name), "test.f%d", i + 1);
		ids[i] = obs_hotkey_register_frontend(name, name, hotkey_callback, NULL);
		obs_key_combination_t combo = {0, obs_key_from_virtual_key((int)(XK_F1 + i))};
		obs_hotkey_load_bindings(ids[i], &combo, 1);
	}
	return 0;
}

static int teardown(void **state)
{
	UNUSED_PARAMETER(state);
	if (obs_up) {
		for (int i = 0; i < BINDINGS; i++)
			obs_hotkey_unregister(ids[i]);
		obs_shutdown();
	}
	if (obs_display)
		XCloseDisplay(obs_display);
	return 0;
}

/* Ten bound keys and the four modifiers: one key map query per poll. */
static void one_keymap_query_per_poll(void **state)
{
	UNUSED_PARAMETER(state);
	if (!obs_up)
		skip();

	/* Let the bindings settle into the poll. */
	os_sleep_ms(4 * POLL_MS);

	uint64_t start = os_gettime_ns();
	long before = os_atomic_load_long(&keymap_queries);
	os_sleep_ms(MEASURE_MS);
	long queries = os_atomic_load_long(&keymap_queries) - before;
	uint64_t elapsed_ms = (os_gettime_ns() - start) / 1000000;

	/* Each poll waits at least POLL_MS after the last one. */
	long max_polls = (long)(elapsed_ms / POLL_MS) + 1;
	fprintf(stderr, "%ld xcb_query_keymap calls in %llu ms (at most %ld polls)\n", queries,
		(unsigned long long)elapsed_ms, max_polls);
	if (queries == 0) {
		fprintf(stderr, "no xcb_query_keymap call reached this executable: the hotkey thread did not poll\n");
		fail();
	}
	assert_true(queries <= max_polls);
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(one_keymap_query_per_poll),
	};
	return cmocka_run_group_tests(tests, setup, teardown);
}
