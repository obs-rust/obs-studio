#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#include <cmocka.h>

#include <X11/Xlib.h>

#include <obs.h>
#include <obs-nix-platform.h>
#include <util/platform.h>

#include "fake-portal.h"
#include "screencast-portal.h"

/* obs-rust/obs-studio#7792: with a ScreenCast portal that was slow while OBS
 * started, OBS waited 25 s for it, registered no screen capture, and loaded
 * the scenes without theirs for the whole session.
 *
 * The real screencast portal code against a fake portal on a private bus. Each
 * case runs in a child process: GTestDBus and obs_startup() work once per
 * process. Needs dbus-daemon and an X display for obs_startup() (xvfb-run is
 * enough), and exits with SKIP_EXIT without them. */

#define SKIP_EXIT 77

#define MONITOR 1
#define WINDOW 2

#define UNIFIED_ID "pipewire-screen-capture-source"
#define MONITOR_ID "pipewire-desktop-capture-source"
#define WINDOW_ID "pipewire-window-capture-source"

/* Far more than a load needs, and far less than the 25 s of GDBus. */
#define LOAD_LIMIT_MS 5000

const char *obs_module_text(const char *val)
{
	return val;
}

#define CHECK(condition)                                                                   \
	do {                                                                               \
		if (!(condition)) {                                                        \
			fprintf(stderr, "%s:%d: %s is false\n", __func__, __LINE__, #condition); \
			return 1;                                                          \
		}                                                                          \
	} while (false)

static void log_handler(int level, const char *format, va_list args, void *param)
{
	UNUSED_PARAMETER(level);
	UNUSED_PARAMETER(param);
	vfprintf(stderr, format, args);
	fputc('\n', stderr);
}

static bool registered(const char *id)
{
	const char *type;

	for (size_t i = 0; obs_enum_input_types(i, &type); i++) {
		if (strcmp(type, id) == 0)
			return true;
	}
	return false;
}

/* Runs the main loop until `*count` is `target`. */
static bool wait_for_calls(volatile gint *count, gint target)
{
	const uint64_t end = os_gettime_ns() + 10000000000ULL;

	while (g_atomic_int_get(count) < target && os_gettime_ns() < end) {
		while (g_main_context_iteration(NULL, FALSE))
			;
		os_sleep_ms(1);
	}
	return g_atomic_int_get(count) >= target;
}

static void run_main_loop(uint32_t ms)
{
	const uint64_t end = os_gettime_ns() + ms * 1000000ULL;

	while (os_gettime_ns() < end) {
		while (g_main_context_iteration(NULL, FALSE))
			;
		os_sleep_ms(1);
	}
}

static uint64_t load_ms(void)
{
	const uint64_t start = os_gettime_ns();

	screencast_portal_load();
	return (os_gettime_ns() - start) / 1000000;
}

static obs_source_t *create_saved_capture(void)
{
	obs_data_t *settings = obs_data_create();
	obs_source_t *source;

	obs_data_set_string(settings, "RestoreToken", "saved-token");
	source = obs_source_create(UNIFIED_ID, "Screen1", settings, NULL);
	obs_data_release(settings);
	return source;
}

static void release_capture(obs_source_t *source)
{
	obs_source_release(source);
	obs_wait_for_destroy_queue();
	run_main_loop(50);
}

/* The bug: the types are there, and the saved capture starts on its own, with
 * its restore token, once the portal answers. */
static int silent_portal(const char *address)
{
	struct fake_portal portal = {.source_types = MONITOR | WINDOW};
	obs_source_t *source;
	uint64_t ms;

	fake_portal_start(&portal, address);
	ms = load_ms();
	fprintf(stderr, "the load took %u ms\n", (unsigned)ms);
	CHECK(registered(UNIFIED_ID));
	CHECK(registered(MONITOR_ID));
	CHECK(registered(WINDOW_ID));
	CHECK(ms < LOAD_LIMIT_MS);

	source = create_saved_capture();
	CHECK(source);
	run_main_loop(100);
	CHECK(obs_source_get_width(source) == 0);

	fake_portal_wake(&portal);
	CHECK(wait_for_calls(&portal.select_sources_calls, 1));
	CHECK(g_atomic_int_get(&portal.create_session_calls) == 1);
	CHECK(portal.restore_token && strcmp(portal.restore_token, "saved-token") == 0);
	CHECK(portal.cursor_mode == 4); /* metadata: the best that it offers */

	release_capture(source);
	fake_portal_stop(&portal);
	return 0;
}

/* The portal dies before it ever answered, and a new one takes its place. */
static int portal_replaced(const char *address)
{
	struct fake_portal dead = {.source_types = MONITOR | WINDOW};
	struct fake_portal next = {.source_types = MONITOR | WINDOW};
	obs_source_t *source;

	fake_portal_start(&dead, address);
	load_ms();
	CHECK(registered(UNIFIED_ID));
	source = create_saved_capture();
	CHECK(source);
	run_main_loop(100);

	fake_portal_stop(&dead);
	run_main_loop(100);
	fake_portal_start(&next, address);
	fake_portal_wake(&next);
	CHECK(wait_for_calls(&next.select_sources_calls, 1));
	CHECK(next.restore_token && strcmp(next.restore_token, "saved-token") == 0);

	release_capture(source);
	fake_portal_stop(&next);
	return 0;
}

/* The old portal loses its name but stays on the bus, and answers when the new
 * one has taken over. What it offers says nothing about the new one. */
static int late_answer_of_replaced_portal(const char *address)
{
	struct fake_portal old = {.source_types = MONITOR | WINDOW, .cursor_modes = 1, .version = 1};
	struct fake_portal next = {.source_types = MONITOR | WINDOW};
	obs_source_t *source;

	fake_portal_start(&old, address);
	load_ms();
	CHECK(registered(UNIFIED_ID));
	source = create_saved_capture();
	CHECK(source);
	run_main_loop(100);

	fake_portal_release_name(&old);
	fake_portal_start(&next, address);
	run_main_loop(100);

	/* Two calls wait in its queue: the load's and the capture's. */
	fake_portal_wake(&old);
	CHECK(wait_for_calls(&old.property_reads, 6));
	run_main_loop(100);

	fake_portal_wake(&next);
	CHECK(wait_for_calls(&next.select_sources_calls, 1));
	CHECK(g_atomic_int_get(&old.create_session_calls) == 0);
	CHECK(next.cursor_mode == 4);
	CHECK(next.restore_token && strcmp(next.restore_token, "saved-token") == 0);

	release_capture(source);
	fake_portal_stop(&old);
	fake_portal_stop(&next);
	return 0;
}

/* The capture goes away while it still waits. */
static int destroyed_while_waiting(const char *address)
{
	struct fake_portal portal = {.source_types = MONITOR | WINDOW};
	obs_source_t *source;

	fake_portal_start(&portal, address);
	load_ms();
	CHECK(registered(UNIFIED_ID));
	source = create_saved_capture();
	CHECK(source);
	run_main_loop(50);
	release_capture(source);

	fake_portal_wake(&portal);
	run_main_loop(300);
	CHECK(g_atomic_int_get(&portal.create_session_calls) == 0);
	fake_portal_stop(&portal);
	return 0;
}

/* Guard: a portal that answers decides which types there are. */
static int monitors_only(const char *address)
{
	struct fake_portal portal = {.source_types = MONITOR};

	fake_portal_start(&portal, address);
	fake_portal_wake(&portal);
	CHECK(load_ms() < LOAD_LIMIT_MS);
	CHECK(registered(UNIFIED_ID));
	CHECK(registered(MONITOR_ID));
	CHECK(!registered(WINDOW_ID));
	fake_portal_stop(&portal);
	return 0;
}

/* Guard: it says that it cannot capture. */
static int nothing_offered(const char *address)
{
	struct fake_portal portal = {.source_types = 0};

	fake_portal_start(&portal, address);
	fake_portal_wake(&portal);
	CHECK(load_ms() < LOAD_LIMIT_MS);
	CHECK(!registered(UNIFIED_ID));
	fake_portal_stop(&portal);
	return 0;
}

/* Guard: a desktop without a portal has no such sources. */
static int no_portal(const char *address)
{
	UNUSED_PARAMETER(address);
	CHECK(load_ms() < LOAD_LIMIT_MS);
	CHECK(!registered(UNIFIED_ID));
	CHECK(!registered(MONITOR_ID));
	CHECK(!registered(WINDOW_ID));
	return 0;
}

static int run_scenario(int (*scenario)(const char *address))
{
	/* Not torn down: the portal code keeps its bus connection, which
	 * g_test_dbus_down() would wait for. GTestDBus stops the bus when the
	 * child exits. */
	GTestDBus *bus = g_test_dbus_new(G_TEST_DBUS_NONE);
	g_autofree char *display_name = g_strdup(getenv("DISPLAY"));
	Display *display;
	int result;

	/* It unsets DISPLAY, which obs_startup() needs. */
	g_test_dbus_up(bus);
	g_setenv("DISPLAY", display_name, TRUE);

	display = XOpenDisplay(NULL);
	if (!display)
		return SKIP_EXIT;
	base_set_log_handler(log_handler, NULL);
	obs_set_nix_platform(OBS_NIX_PLATFORM_X11_EGL);
	obs_set_nix_platform_display(display);
	if (!obs_startup("en-US", NULL, NULL)) {
		fprintf(stderr, "skipped: obs_startup failed\n");
		return SKIP_EXIT;
	}

	result = scenario(g_test_dbus_get_bus_address(bus));
	if (result == 0) {
		obs_shutdown();
		screencast_portal_unload();
	}
	return result;
}

static void in_child(int (*scenario)(const char *address))
{
	int status = 0;
	pid_t pid;

	fflush(stderr);
	pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		/* Report a crash or a hang as a signal. */
		signal(SIGSEGV, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		signal(SIGALRM, SIG_DFL);
		alarm(60);
		_exit(run_scenario(scenario));
	}

	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (WIFEXITED(status) && WEXITSTATUS(status) == SKIP_EXIT)
		skip();
	if (WIFSIGNALED(status))
		fprintf(stderr, "the case ended with signal %d\n", WTERMSIG(status));
	assert_true(WIFEXITED(status));
	assert_int_equal(WEXITSTATUS(status), 0);
}

static void silent_portal_keeps_the_captures(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(silent_portal);
}

static void a_replaced_portal_starts_the_capture(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(portal_replaced);
}

static void a_replaced_portal_answers_too_late(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(late_answer_of_replaced_portal);
}

static void a_waiting_capture_can_be_destroyed(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(destroyed_while_waiting);
}

static void an_answer_decides_the_types(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(monitors_only);
	in_child(nothing_offered);
}

static void no_portal_no_captures(void **state)
{
	UNUSED_PARAMETER(state);
	in_child(no_portal);
}

static bool have_prerequisites(void)
{
	g_autofree char *dbus_daemon = g_find_program_in_path("dbus-daemon");
	Display *display = getenv("DISPLAY") ? XOpenDisplay(NULL) : NULL;

	if (!dbus_daemon || !display) {
		fprintf(stderr, "skipped: needs an X display (xvfb-run) and dbus-daemon\n");
		return false;
	}
	XCloseDisplay(display);
	return true;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(silent_portal_keeps_the_captures),
		cmocka_unit_test(a_replaced_portal_starts_the_capture),
		cmocka_unit_test(a_replaced_portal_answers_too_late),
		cmocka_unit_test(a_waiting_capture_can_be_destroyed),
		cmocka_unit_test(an_answer_decides_the_types),
		cmocka_unit_test(no_portal_no_captures),
	};

	if (!have_prerequisites())
		return SKIP_EXIT;

	return cmocka_run_group_tests(tests, NULL, NULL);
}
