/* The audio thread starts at once on Linux, also when the desktop's D-Bus
 * services are slow (#7870). Sources that deliver audio before its first tick
 * make libobs add buffering, which stays for the whole session.
 *
 * The hybrid libobs asks the Realtime portal and rtkit for the audio thread's
 * priority. The original C does not, and passes the silent bus case.
 *
 *   - a session bus that accepts the connection but never answers does not
 *     hold up the first tick, nor audio_output_close();
 *   - a portal that answers still gets the request for the audio thread
 *     (hybrid only);
 *   - obs_shutdown() ends a request that the portal has not answered yet, and
 *     does not wait for its timeout (hybrid only).
 *
 * The user's buses are never touched: the environment names the test's own.
 * obs_startup() needs a display on Linux. */

#define _GNU_SOURCE
#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <cmocka.h>
#include <dlfcn.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#include <gio/gio.h>

#include <obs.h>
#include <media-io/audio-io.h>
#include <util/base.h>
#include <util/platform.h>
#include <util/threading.h>

#define PORTAL_NAME "org.freedesktop.portal.Desktop"
#define PORTAL_PATH "/org/freedesktop/portal/desktop"
#define NO_BUS "unix:path=/nonexistent/test_audio_thread_start"

/* Long enough for a loaded machine; only a hang gets near it. */
#define TICK_LIMIT_MS 10000
/* The silent bus hangs up after this, so that a wait for it ends. */
#define SILENT_BUS_MS 20000
#define CLOSE_LIMIT_MS 5000
/* Half of the timeout of one D-Bus call in libobs. */
#define CALL_LIMIT_MS 250

static bool obs_up;

/* ------------------------------------------------------------------------ */
/* An audio output that notes its thread and its first tick                  */

struct ticks {
	os_event_t *first;
	volatile long tid;
};

static bool input(void *param, uint64_t start_ts, uint64_t end_ts, uint64_t *new_ts, uint32_t active_mixers,
		  struct audio_output_data *mixes)
{
	struct ticks *ticks = param;
	(void)end_ts;
	(void)active_mixers;
	(void)mixes;
	*new_ts = start_ts;
	os_atomic_set_long(&ticks->tid, (long)syscall(SYS_gettid));
	os_event_signal(ticks->first);
	return true;
}

static audio_t *open_output(struct ticks *ticks)
{
	struct audio_output_info info = {
		.name = "start",
		.samples_per_sec = 48000,
		.format = AUDIO_FORMAT_FLOAT_PLANAR,
		.speakers = SPEAKERS_STEREO,
		.input_callback = input,
		.input_param = ticks,
	};
	audio_t *audio = NULL;
	assert_int_equal(os_event_init(&ticks->first, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(audio_output_open(&audio, &info), AUDIO_OUTPUT_SUCCESS);
	return audio;
}

/* ------------------------------------------------------------------------ */
/* A bus that accepts connections and never answers                          */

struct silent_bus {
	int fd;
	char dir[64];
	char path[108];
	pthread_t thread;
	os_event_t *stop;
};

static void *hang_up_later(void *data)
{
	struct silent_bus *bus = data;
	os_event_timedwait(bus->stop, SILENT_BUS_MS);
	close(bus->fd);
	return NULL;
}

static void silent_bus_start(struct silent_bus *bus)
{
	struct sockaddr_un address = {.sun_family = AF_UNIX};
	strcpy(bus->dir, "/tmp/obs-silent-bus-XXXXXX");
	assert_non_null(mkdtemp(bus->dir));
	snprintf(bus->path, sizeof(bus->path), "%s/bus", bus->dir);
	strcpy(address.sun_path, bus->path);
	bus->fd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
	assert_true(bus->fd >= 0);
	assert_int_equal(bind(bus->fd, (struct sockaddr *)&address, sizeof(address)), 0);
	/* The kernel completes connections up to the backlog; none is accepted. */
	assert_int_equal(listen(bus->fd, 8), 0);
	assert_int_equal(os_event_init(&bus->stop, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(pthread_create(&bus->thread, NULL, hang_up_later, bus), 0);

	char value[128];
	snprintf(value, sizeof(value), "unix:path=%s", bus->path);
	setenv("DBUS_SESSION_BUS_ADDRESS", value, 1);
}

static void silent_bus_stop(struct silent_bus *bus)
{
	os_event_signal(bus->stop);
	pthread_join(bus->thread, NULL);
	os_event_destroy(bus->stop);
	unlink(bus->path);
	rmdir(bus->dir);
	setenv("DBUS_SESSION_BUS_ADDRESS", NO_BUS, 1);
}

static void a_silent_bus_does_not_hold_up_the_audio_thread(void **state)
{
	(void)state;
	struct silent_bus bus = {0};
	struct ticks ticks = {0};
	silent_bus_start(&bus);

	audio_t *audio = open_output(&ticks);
	const int ticked = os_event_timedwait(ticks.first, TICK_LIMIT_MS);
	const uint64_t start = os_gettime_ns();
	audio_output_close(audio);
	const int close_ms = (int)((os_gettime_ns() - start) / 1000000);
	silent_bus_stop(&bus);
	os_event_destroy(ticks.first);

	fprintf(stderr, "first tick: %s, audio_output_close(): %d ms\n", ticked == 0 ? "yes" : "no", close_ms);
	assert_int_equal(ticked, 0);
	assert_true(close_ms < CLOSE_LIMIT_MS);
}

/* ------------------------------------------------------------------------ */
/* A Realtime portal that grants the request                                 */

static const char portal_xml[] = "<node><interface name='org.freedesktop.portal.Realtime'>"
				 "<method name='MakeThreadRealtimeWithPID'>"
				 "<arg type='t' direction='in'/><arg type='t' direction='in'/>"
				 "<arg type='u' direction='in'/></method>"
				 "<property name='MaxRealtimePriority' type='i' access='read'/>"
				 "<property name='MinNiceLevel' type='i' access='read'/>"
				 "<property name='RTTimeUSecMax' type='x' access='read'/>"
				 "</interface></node>";

static struct {
	GTestDBus *bus;
	GMainContext *context;
	GMainLoop *loop;
	GThread *thread;
	os_event_t *ready;
	os_event_t *asked;
	bool serving;
	/* The portal keeps the next request unanswered until `let_go`. */
	volatile bool hold;
	os_event_t *held;
	os_event_t *let_go;
	volatile long pid;
	volatile long tid;
	volatile long priority;
} portal;

static void portal_call(GDBusConnection *connection, const char *sender, const char *path, const char *interface,
			const char *method, GVariant *params, GDBusMethodInvocation *invocation, gpointer data)
{
	guint64 pid = 0;
	guint64 tid = 0;
	guint32 priority = 0;
	(void)connection;
	(void)sender;
	(void)path;
	(void)interface;
	(void)method;
	(void)data;
	g_variant_get(params, "(ttu)", &pid, &tid, &priority);
	os_atomic_set_long(&portal.pid, (long)pid);
	os_atomic_set_long(&portal.tid, (long)tid);
	os_atomic_set_long(&portal.priority, (long)priority);
	g_dbus_method_invocation_return_value(invocation, NULL);
	os_event_signal(portal.asked);
}

static GVariant *portal_property(GDBusConnection *connection, const char *sender, const char *path,
				 const char *interface, const char *name, GError **error, gpointer data)
{
	(void)connection;
	(void)sender;
	(void)path;
	(void)interface;
	(void)error;
	(void)data;
	if (os_atomic_load_bool(&portal.hold)) {
		os_event_signal(portal.held);
		os_event_timedwait(portal.let_go, SILENT_BUS_MS);
	}
	if (strcmp(name, "MaxRealtimePriority") == 0)
		return g_variant_new_int32(20);
	if (strcmp(name, "MinNiceLevel") == 0)
		return g_variant_new_int32(-15);
	return g_variant_new_int64(200000);
}

static const GDBusInterfaceVTable portal_vtable = {.method_call = portal_call, .get_property = portal_property};

static gpointer portal_thread(gpointer data)
{
	(void)data;
	g_main_context_push_thread_default(portal.context);
	GDBusNodeInfo *info = g_dbus_node_info_new_for_xml(portal_xml, NULL);
	GDBusConnection *connection = g_dbus_connection_new_for_address_sync(
		g_test_dbus_get_bus_address(portal.bus),
		G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION, NULL,
		NULL, NULL);
	guint object = 0;
	if (connection)
		object = g_dbus_connection_register_object(connection, PORTAL_PATH, info->interfaces[0], &portal_vtable,
							   NULL, NULL, NULL);
	if (object) {
		GVariant *reply = g_dbus_connection_call_sync(connection, "org.freedesktop.DBus",
							      "/org/freedesktop/DBus", "org.freedesktop.DBus",
							      "RequestName", g_variant_new("(su)", PORTAL_NAME, 4),
							      G_VARIANT_TYPE("(u)"), G_DBUS_CALL_FLAGS_NONE, -1, NULL,
							      NULL);
		portal.serving = reply != NULL;
		if (reply)
			g_variant_unref(reply);
	}
	os_event_signal(portal.ready);
	if (portal.serving)
		g_main_loop_run(portal.loop);

	if (object)
		g_dbus_connection_unregister_object(connection, object);
	if (connection) {
		g_dbus_connection_close_sync(connection, NULL, NULL);
		g_object_unref(connection);
	}
	g_dbus_node_info_unref(info);
	g_main_context_pop_thread_default(portal.context);
	return NULL;
}

/* The loaded libobs is the C reference (Tier 2 runs it from its own
 * directory with LD_LIBRARY_PATH). */
static bool loaded_c_reference(void)
{
	Dl_info info;
	if (!dladdr((void *)obs_startup, &info) || !info.dli_fname)
		return false;
	return strstr(info.dli_fname, "obs-c-reference") != NULL;
}

static void portal_start(void)
{
	/* Not the direct call, which needs no portal. */
	struct rlimit limit;
	assert_int_equal(getrlimit(RLIMIT_RTPRIO, &limit), 0);
	limit.rlim_cur = 0;
	assert_int_equal(setrlimit(RLIMIT_RTPRIO, &limit), 0);

	memset(&portal, 0, sizeof(portal));
	portal.bus = g_test_dbus_new(G_TEST_DBUS_NONE);
	g_test_dbus_up(portal.bus);
	portal.context = g_main_context_new();
	portal.loop = g_main_loop_new(portal.context, FALSE);
	assert_int_equal(os_event_init(&portal.ready, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&portal.asked, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&portal.held, OS_EVENT_TYPE_MANUAL), 0);
	assert_int_equal(os_event_init(&portal.let_go, OS_EVENT_TYPE_MANUAL), 0);
	portal.thread = g_thread_new("fake-portal", portal_thread, NULL);
	os_event_wait(portal.ready);
	assert_true(portal.serving);
}

static void portal_stop(void)
{
	os_event_signal(portal.let_go);
	g_main_loop_quit(portal.loop);
	g_thread_join(portal.thread);
	g_main_loop_unref(portal.loop);
	g_main_context_unref(portal.context);
	os_event_destroy(portal.ready);
	os_event_destroy(portal.asked);
	os_event_destroy(portal.held);
	os_event_destroy(portal.let_go);
	g_test_dbus_down(portal.bus);
	g_object_unref(portal.bus);
	setenv("DBUS_SESSION_BUS_ADDRESS", NO_BUS, 1);
}

static void a_portal_is_asked_for_the_audio_thread(void **state)
{
	(void)state;
	/* The C reference makes no request; the other case covers it. */
	if (loaded_c_reference())
		skip();
	portal_start();

	struct ticks ticks = {0};
	audio_t *audio = open_output(&ticks);
	assert_int_equal(os_event_timedwait(ticks.first, TICK_LIMIT_MS), 0);
	assert_int_equal(os_event_timedwait(portal.asked, TICK_LIMIT_MS), 0);
	assert_int_equal(os_atomic_load_long(&portal.pid), getpid());
	assert_int_equal(os_atomic_load_long(&portal.tid), os_atomic_load_long(&ticks.tid));
	assert_int_equal(os_atomic_load_long(&portal.priority), 20);
	audio_output_close(audio);
	os_event_destroy(ticks.first);

	portal_stop();
}

/* The line that ends a request, which a cancelled one does not log. */
static void watch_log(int level, const char *format, va_list args, void *param)
{
	char line[512];
	(void)level;
	vsnprintf(line, sizeof(line), format, args);
	if (strncmp(line, "audio thread: ", 14) == 0)
		os_atomic_inc_long((volatile long *)param);
}

/* Last: it shuts OBS down. */
static void shutdown_ends_a_request_without_an_answer(void **state)
{
	(void)state;
	if (loaded_c_reference())
		skip();
	portal_start();
	os_atomic_set_bool(&portal.hold, true);

	static volatile long answers;
	log_handler_t old_handler;
	void *old_param;
	base_get_log_handler(&old_handler, &old_param);
	base_set_log_handler(watch_log, (void *)&answers);

	struct obs_audio_info info = {.samples_per_sec = 48000, .speakers = SPEAKERS_STEREO};
	const bool reset = obs_reset_audio(&info);
	const int held = os_event_timedwait(portal.held, TICK_LIMIT_MS);
	const uint64_t start = os_gettime_ns();
	obs_shutdown();
	const int took_ms = (int)((os_gettime_ns() - start) / 1000000);
	const long answered = os_atomic_load_long(&answers);
	obs_up = false;
	base_set_log_handler(old_handler, old_param);
	portal_stop();

	fprintf(stderr, "obs_shutdown(): %d ms, request %s\n", took_ms, answered ? "timed out" : "cancelled");
	assert_true(reset);
	assert_int_equal(held, 0);
	/* On a stalled machine the call can time out before the shutdown starts;
	 * the shutdown did not wait for it then. */
	assert_true(!answered || took_ms < CALL_LIMIT_MS);
}

/* GLib forks a watcher process at the first g_test_dbus_up(), and the watcher
 * ends with exit() after this process. Forked once libobs runs, it holds the
 * memory of libobs's threads without the threads, and LeakSanitizer reports
 * their blocks as leaks there (#8080). Fork it before obs_startup(). The bus
 * unsets DISPLAY, which obs_startup() needs. */
static void start_bus_watcher(void)
{
	const char *display = getenv("DISPLAY");
	char *saved = display ? strdup(display) : NULL;
	GTestDBus *bus = g_test_dbus_new(G_TEST_DBUS_NONE);
	g_test_dbus_up(bus);
	g_test_dbus_down(bus);
	g_object_unref(bus);
	if (saved) {
		setenv("DISPLAY", saved, 1);
		free(saved);
	}
}

static int group_setup(void **state)
{
	(void)state;
	start_bus_watcher();
	setenv("DBUS_SESSION_BUS_ADDRESS", NO_BUS, 1);
	setenv("DBUS_SYSTEM_BUS_ADDRESS", NO_BUS, 1);
	obs_up = obs_startup("en-US", NULL, NULL);
	return obs_up ? 0 : -1;
}

static int group_teardown(void **state)
{
	(void)state;
	if (obs_up)
		obs_shutdown();
	return 0;
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		/* First: libobs remembers a request that failed. */
		cmocka_unit_test(a_portal_is_asked_for_the_audio_thread),
		cmocka_unit_test(a_silent_bus_does_not_hold_up_the_audio_thread),
		cmocka_unit_test(shutdown_ends_a_request_without_an_answer),
	};
	return cmocka_run_group_tests(tests, group_setup, group_teardown);
}
