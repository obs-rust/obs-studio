#pragma once

#include <gio/gio.h>
#include <pthread.h>
#include <stdio.h>
#include <util/threading.h>

/* A fake org.freedesktop.portal.Desktop for tests of what OBS does while the
 * portal is slow (obs-rust/obs-studio#7791, #7792).
 *
 * It owns the portal's name on a private bus (GTestDBus, never the user's
 * session bus) but is silent, like a portal that gets no CPU time: calls wait
 * in its queue until fake_portal_wake(). After that it answers properties, and
 * CreateSession of org.freedesktop.portal.ScreenCast. It counts the calls and
 * keeps what SelectSources asked for, which it leaves unanswered. */

struct fake_portal {
	/* Set before fake_portal_start(). */
	uint32_t source_types;
	uint32_t cursor_modes; /* 0: all of them */
	uint32_t version;      /* 0: 4, which has restore tokens */

	GMainContext *context;
	GMainLoop *loop;
	GDBusConnection *connection;
	const char *address;
	os_event_t *owns_name;
	os_event_t *wake;
	volatile bool stopping;
	pthread_t thread;

	/* Read after fake_portal_stop(), or with atomics. */
	volatile gint property_reads;
	volatile gint create_session_calls;
	volatile gint select_sources_calls;
	uint32_t cursor_mode;
	char *restore_token;
};

static const char fake_portal_xml[] = "<node>"
				      " <interface name='org.freedesktop.portal.ScreenCast'>"
				      "  <method name='CreateSession'>"
				      "   <arg type='a{sv}' direction='in'/><arg type='o' direction='out'/>"
				      "  </method>"
				      "  <method name='SelectSources'>"
				      "   <arg type='o' direction='in'/><arg type='a{sv}' direction='in'/>"
				      "   <arg type='o' direction='out'/>"
				      "  </method>"
				      "  <property name='AvailableSourceTypes' type='u' access='read'/>"
				      "  <property name='AvailableCursorModes' type='u' access='read'/>"
				      "  <property name='version' type='u' access='read'/>"
				      " </interface>"
				      "</node>";

static void fake_portal_method_call(GDBusConnection *connection, const char *sender, const char *object_path,
				    const char *interface_name, const char *method_name, GVariant *parameters,
				    GDBusMethodInvocation *invocation, gpointer user_data)
{
	struct fake_portal *portal = user_data;
	g_autoptr(GVariant) options = g_variant_get_child_value(parameters, g_variant_n_children(parameters) - 1);
	g_autofree char *sender_part = g_strdelimit(g_strdup(sender + 1), ".", '_');
	g_autofree char *request_path = NULL;
	const char *token = NULL;

	(void)object_path;
	(void)interface_name;

	g_variant_lookup(options, "handle_token", "&s", &token);
	request_path = g_strdup_printf("/org/freedesktop/portal/desktop/request/%s/%s", sender_part, token);
	g_dbus_method_invocation_return_value(invocation, g_variant_new("(o)", request_path));

	if (strcmp(method_name, "CreateSession") == 0) {
		g_autofree char *session_path = NULL;
		GVariantBuilder results;

		g_variant_lookup(options, "session_handle_token", "&s", &token);
		session_path = g_strdup_printf("/org/freedesktop/portal/desktop/session/%s/%s", sender_part, token);
		g_variant_builder_init(&results, G_VARIANT_TYPE_VARDICT);
		g_variant_builder_add(&results, "{sv}", "session_handle", g_variant_new_string(session_path));
		g_dbus_connection_emit_signal(connection, sender, request_path, "org.freedesktop.portal.Request",
					      "Response",
					      g_variant_new("(u@a{sv})", 0, g_variant_builder_end(&results)), NULL);
		g_atomic_int_inc(&portal->create_session_calls);
	} else {
		g_free(portal->restore_token);
		portal->restore_token = NULL;
		g_variant_lookup(options, "restore_token", "s", &portal->restore_token);
		g_variant_lookup(options, "cursor_mode", "u", &portal->cursor_mode);
		g_atomic_int_inc(&portal->select_sources_calls);
	}
}

static GVariant *fake_portal_get_property(GDBusConnection *connection, const char *sender, const char *object_path,
					  const char *interface_name, const char *property_name, GError **error,
					  gpointer user_data)
{
	struct fake_portal *portal = user_data;

	(void)connection;
	(void)sender;
	(void)object_path;
	(void)interface_name;
	(void)error;

	g_atomic_int_inc(&portal->property_reads);
	if (strcmp(property_name, "AvailableSourceTypes") == 0) {
		return g_variant_new_uint32(portal->source_types);
	}
	if (strcmp(property_name, "AvailableCursorModes") == 0) {
		return g_variant_new_uint32(portal->cursor_modes ? portal->cursor_modes : 7);
	}
	return g_variant_new_uint32(portal->version ? portal->version : 4);
}

static const GDBusInterfaceVTable fake_portal_vtable = {
	.method_call = fake_portal_method_call,
	.get_property = fake_portal_get_property,
};

static void *fake_portal_thread(void *data)
{
	struct fake_portal *portal = data;
	g_autoptr(GDBusNodeInfo) node = g_dbus_node_info_new_for_xml(fake_portal_xml, NULL);
	g_autoptr(GVariant) reply = NULL;

	g_main_context_push_thread_default(portal->context);
	portal->connection = g_dbus_connection_new_for_address_sync(
		portal->address,
		G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT | G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION, NULL,
		NULL, NULL);
	g_dbus_connection_register_object(portal->connection, "/org/freedesktop/portal/desktop", node->interfaces[0],
					  &fake_portal_vtable, portal, NULL, NULL);
	reply = g_dbus_connection_call_sync(portal->connection, "org.freedesktop.DBus", "/org/freedesktop/DBus",
					    "org.freedesktop.DBus", "RequestName",
					    g_variant_new("(su)", "org.freedesktop.portal.Desktop", 0), NULL,
					    G_DBUS_CALL_FLAGS_NONE, -1, NULL, NULL);
	os_event_signal(portal->owns_name);

	/* Silent: GDBus queues the calls for this context, which nobody runs. */
	os_event_wait(portal->wake);
	if (!portal->stopping) {
		g_main_loop_run(portal->loop);
	}

	/* Gives up the name; calls without an answer get an error. */
	g_dbus_connection_close_sync(portal->connection, NULL, NULL);
	g_clear_object(&portal->connection);
	g_main_context_pop_thread_default(portal->context);
	return NULL;
}

/* Returns once the portal owns its name. It is silent. */
static void fake_portal_start(struct fake_portal *portal, const char *bus_address)
{
	portal->address = bus_address;
	portal->context = g_main_context_new();
	portal->loop = g_main_loop_new(portal->context, FALSE);
	os_event_init(&portal->owns_name, OS_EVENT_TYPE_MANUAL);
	os_event_init(&portal->wake, OS_EVENT_TYPE_MANUAL);
	pthread_create(&portal->thread, NULL, fake_portal_thread, portal);
	os_event_wait(portal->owns_name);
}

/* It answers from here on, first what is waiting. */
static void fake_portal_wake(struct fake_portal *portal)
{
	os_event_signal(portal->wake);
}

/* It gives up its name but stays on the bus, where it can still answer the
 * calls that it got before. */
static void fake_portal_release_name(struct fake_portal *portal)
{
	g_autoptr(GVariant)
		reply = g_dbus_connection_call_sync(portal->connection, "org.freedesktop.DBus", "/org/freedesktop/DBus",
						    "org.freedesktop.DBus", "ReleaseName",
						    g_variant_new("(s)", "org.freedesktop.portal.Desktop"), NULL,
						    G_DBUS_CALL_FLAGS_NONE, -1, NULL, NULL);
}

static gboolean fake_portal_quit(gpointer data)
{
	g_main_loop_quit(data);
	return G_SOURCE_REMOVE;
}

/* It gives up its name, also if it never woke up. */
static void fake_portal_stop(struct fake_portal *portal)
{
	portal->stopping = true;
	g_main_context_invoke(portal->context, fake_portal_quit, portal->loop);
	os_event_signal(portal->wake);
	pthread_join(portal->thread, NULL);
	g_main_loop_unref(portal->loop);
	g_main_context_unref(portal->context);
	os_event_destroy(portal->owns_name);
	os_event_destroy(portal->wake);
}
