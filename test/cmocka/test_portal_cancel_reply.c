#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
#include <cmocka.h>

#include <gio/gio.h>

#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#include "portal.h"

/* obs-rust/obs-studio#2099: test_screencast_portal_teardown hangs now and
 * then, right after "[portals] Request cancelled".
 *
 * Cancelling a portal request runs the portal code's "cancelled" handler
 * while GLib is still emitting the signal. If a reply to a method call made
 * with the same cancellable reaches the GDBus worker thread at that moment,
 * the worker takes the connection lock and then waits in
 * g_cancellable_disconnect() for the emission to end. A handler that calls
 * into the same connection (a Close request, a signal unsubscribe) waits for
 * that lock: neither thread moves again.
 *
 * Here the reply is sent from inside the cancellation, before the portal
 * code's handler runs, and the test gives the worker time to reach
 * g_cancellable_disconnect(). The scenario runs on a private D-Bus bus
 * (GTestDBus), never the user's session bus, in a child process with an
 * alarm, because the failure is a hang. */

#define SKIP_EXIT 77

static const char held_xml[] = "<node>"
			       " <interface name='org.obsproject.Test.Held'>"
			       "  <method name='Hold'/>"
			       " </interface>"
			       "</node>";

struct held_service {
	GMainContext *context;
	GMainLoop *loop;
	GDBusConnection *connection;
	const char *address;
	GDBusMethodInvocation *invocation;
	os_event_t *ready;
	os_event_t *call_held;
	pthread_t thread;
};

static void held_method_call(GDBusConnection *connection, const char *sender, const char *object_path,
			     const char *interface_name, const char *method_name, GVariant *parameters,
			     GDBusMethodInvocation *invocation, gpointer user_data)
{
	struct held_service *service = user_data;

	UNUSED_PARAMETER(connection);
	UNUSED_PARAMETER(sender);
	UNUSED_PARAMETER(object_path);
	UNUSED_PARAMETER(interface_name);
	UNUSED_PARAMETER(method_name);
	UNUSED_PARAMETER(parameters);

	/* No reply yet: it is sent while the cancellable is cancelled. */
	service->invocation = invocation;
	os_event_signal(service->call_held);
}

static const GDBusInterfaceVTable held_vtable = {
	.method_call = held_method_call,
};

static void *held_service_thread(void *data)
{
	struct held_service *service = data;
	g_autoptr(GDBusNodeInfo) node = NULL;
	g_autoptr(GVariant) reply = NULL;

	g_main_context_push_thread_default(service->context);

	service->connection = g_dbus_connection_new_for_address_sync(
		service->address,
		G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION, NULL,
		NULL, NULL);
	node = g_dbus_node_info_new_for_xml(held_xml, NULL);
	g_dbus_connection_register_object(service->connection, "/org/obsproject/Test", node->interfaces[0],
					  &held_vtable, service, NULL, NULL);
	reply = g_dbus_connection_call_sync(service->connection, "org.freedesktop.DBus", "/org/freedesktop/DBus",
					    "org.freedesktop.DBus", "RequestName",
					    g_variant_new("(su)", "org.obsproject.Test", 0), NULL,
					    G_DBUS_CALL_FLAGS_NONE, -1, NULL, NULL);
	os_event_signal(service->ready);

	g_main_loop_run(service->loop);

	g_main_context_pop_thread_default(service->context);
	return NULL;
}

static gboolean send_held_reply(gpointer data)
{
	struct held_service *service = data;

	g_dbus_method_invocation_return_value(service->invocation, NULL);
	service->invocation = NULL;
	return G_SOURCE_REMOVE;
}

static void reply_while_cancelling(GCancellable *cancellable, gpointer data)
{
	struct held_service *service = data;

	UNUSED_PARAMETER(cancellable);

	/* Connected before the portal code's handler, so this runs first. The
	 * worker thread receives the reply while the emission goes on. */
	g_main_context_invoke(service->context, send_held_reply, service);
	os_sleep_ms(500);
}

static void hold_finished(GObject *object, GAsyncResult *result, gpointer data)
{
	g_autoptr(GVariant) reply = g_dbus_connection_call_finish(G_DBUS_CONNECTION(object), result, NULL);
	bool *finished = data;

	*finished = true;
}

static void response_received(GVariant *parameters, void *data)
{
	bool *responded = data;

	UNUSED_PARAMETER(parameters);
	*responded = true;
}

static void iterate_main_loop(uint32_t ms)
{
	uint64_t end = os_gettime_ns() + ms * 1000000ULL;

	while (os_gettime_ns() < end) {
		while (g_main_context_iteration(NULL, FALSE))
			;
		os_sleep_ms(1);
	}
}

static int run_scenario(void)
{
	struct held_service service = {0};
	/* Not torn down: the portal code keeps its bus connection, which
	 * g_test_dbus_down() would wait for. The child exits instead. */
	GTestDBus *bus;
	g_autofree char *dbus_daemon = g_find_program_in_path("dbus-daemon");
	g_autoptr(GCancellable) cancellable = NULL;
	char *request_path = NULL;
	bool finished = false;
	bool responded = false;

	if (!dbus_daemon) {
		fprintf(stderr, "skipped: needs dbus-daemon for a private bus\n");
		return SKIP_EXIT;
	}

	/* A private bus, which the portal code connects to as its session
	 * bus. */
	bus = g_test_dbus_new(G_TEST_DBUS_NONE);
	g_test_dbus_up(bus);

	service.address = g_test_dbus_get_bus_address(bus);
	service.context = g_main_context_new();
	service.loop = g_main_loop_new(service.context, FALSE);
	os_event_init(&service.ready, OS_EVENT_TYPE_MANUAL);
	os_event_init(&service.call_held, OS_EVENT_TYPE_MANUAL);
	pthread_create(&service.thread, NULL, held_service_thread, &service);
	os_event_wait(service.ready);

	cancellable = g_cancellable_new();
	g_signal_connect(cancellable, "cancelled", G_CALLBACK(reply_while_cancelling), &service);

	/* A method call in flight with the cancellable, as the screencast
	 * capture's Start call is when it is destroyed. */
	g_dbus_connection_call(portal_get_dbus_connection(), "org.obsproject.Test", "/org/obsproject/Test",
			       "org.obsproject.Test.Held", "Hold", NULL, NULL, G_DBUS_CALL_FLAGS_NONE, -1, cancellable,
			       hold_finished, &finished);
	if (os_event_timedwait(service.call_held, 5000) != 0) {
		fprintf(stderr, "the held call never reached the service\n");
		return 1;
	}

	/* A portal request waiting for its Response signal. */
	portal_create_request_path(&request_path, NULL);
	portal_signal_subscribe(request_path, cancellable, response_received, &responded);
	bfree(request_path);

	fprintf(stderr, "cancelling\n");
	g_cancellable_cancel(cancellable);
	fprintf(stderr, "cancelled\n");

	iterate_main_loop(500);
	if (!finished) {
		fprintf(stderr, "the held call never finished\n");
		return 1;
	}
	if (responded) {
		fprintf(stderr, "a cancelled request still reported a response\n");
		return 1;
	}

	g_main_loop_quit(service.loop);
	pthread_join(service.thread, NULL);
	return 0;
}

static void cancel_during_reply_does_not_hang(void **state)
{
	UNUSED_PARAMETER(state);
	int status = 0;
	pid_t pid;

	fflush(stderr);
	pid = fork();
	assert_true(pid >= 0);
	if (pid == 0) {
		signal(SIGSEGV, SIG_DFL);
		signal(SIGABRT, SIG_DFL);
		signal(SIGBUS, SIG_DFL);
		/* A hang fails too. */
		signal(SIGALRM, SIG_DFL);
		alarm(10);
		_exit(run_scenario());
	}

	assert_int_equal(waitpid(pid, &status, 0), pid);
	if (WIFEXITED(status) && WEXITSTATUS(status) == SKIP_EXIT)
		skip();

	if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
		fprintf(stderr, "cancelling a portal request during a reply %s %d\n",
			WIFSIGNALED(status) ? "ended with signal" : "failed with exit status",
			WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status));
		fail();
	}
}

int main(void)
{
	const struct CMUnitTest tests[] = {
		cmocka_unit_test(cancel_during_reply_does_not_hang),
	};

	return cmocka_run_group_tests(tests, NULL, NULL);
}
