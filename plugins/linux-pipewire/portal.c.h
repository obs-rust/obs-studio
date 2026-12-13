/* portal.c
 *
 * Copyright 2021 Georges Basile Stavracas Neto <georges.stavracas@gmail.com>
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

#include "plugins/linux-pipewire/build/linux-pipewire-nix.pch.h"

struct portal_signal_call {
	GCancellable *cancellable;
	portal_signal_callback callback;
	gpointer user_data;
	char *request_path;
	guint signal_id;
	gulong cancelled_id;
	/* Where the Response signal is handled: the thread-default main
	 * context when the request was made. */
	GMainContext *context;
	gint cancelled;
};

#define REQUEST_PATH "/org/freedesktop/portal/desktop/request/%s/obs%u"
#define SESSION_PATH "/org/freedesktop/portal/desktop/session/%s/obs%u"

static GDBusConnection *portal_connection = NULL;

static void ensure_connection(void)
{
	g_autoptr(GError) error = NULL;
	if (!portal_connection) {
		portal_connection = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);

		if (error) {
			blog(LOG_WARNING, "[portals] Error retrieving D-Bus connection: %s", error->message);
			return;
		}
	}
}

char *get_sender_name(void);
char *get_sender_name(void)
{
	char *sender_name;
	char *aux;

	ensure_connection();

	sender_name = bstrdup(g_dbus_connection_get_unique_name(portal_connection) + 1);

	/* Replace dots by underscores */
	while ((aux = strstr(sender_name, ".")) != NULL)
		*aux = '_';

	return sender_name;
}

GDBusConnection *portal_get_dbus_connection(void)
{
	ensure_connection();
	return portal_connection;
}

void portal_create_request_path(char **out_path, char **out_token)
{
	static uint32_t request_token_count = 0;

	request_token_count++;

	if (out_token) {
		struct dstr str;
		dstr_init(&str);
		dstr_printf(&str, "obs%u", request_token_count);
		*out_token = str.array;
	}

	if (out_path) {
		char *sender_name;
		struct dstr str;

		sender_name = get_sender_name();

		dstr_init(&str);
		dstr_printf(&str, REQUEST_PATH, sender_name, request_token_count);
		*out_path = str.array;

		bfree(sender_name);
	}
}

void portal_create_session_path(char **out_path, char **out_token)
{
	static uint32_t session_token_count = 0;

	session_token_count++;

	if (out_token) {
		struct dstr str;
		dstr_init(&str);
		dstr_printf(&str, "obs%u", session_token_count);
		*out_token = str.array;
	}

	if (out_path) {
		char *sender_name;
		struct dstr str;

		sender_name = get_sender_name();

		dstr_init(&str);
		dstr_printf(&str, SESSION_PATH, sender_name, session_token_count);
		*out_path = str.array;

		bfree(sender_name);
	}
}

static void portal_signal_call_free(struct portal_signal_call *call)
{
	if (call->signal_id)
		g_dbus_connection_signal_unsubscribe(portal_get_dbus_connection(), call->signal_id);

	if (call->cancelled_id > 0)
		g_signal_handler_disconnect(call->cancellable, call->cancelled_id);

	g_clear_pointer(&call->request_path, bfree);
	g_clear_pointer(&call->context, g_main_context_unref);
	bfree(call);
}

static gboolean close_cancelled_request(void *data)
{
	struct portal_signal_call *call = data;

	g_dbus_connection_call(portal_get_dbus_connection(), "org.freedesktop.portal.Desktop", call->request_path,
			       "org.freedesktop.portal.Request", "Close", NULL, NULL, G_DBUS_CALL_FLAGS_NONE, -1, NULL,
			       NULL, NULL);

	portal_signal_call_free(call);
	return G_SOURCE_REMOVE;
}

static void on_cancelled_cb(GCancellable *cancellable, void *data)
{
	UNUSED_PARAMETER(cancellable);

	struct portal_signal_call *call = data;
	GSource *source;

	blog(LOG_INFO, "[portals] Request cancelled");

	/* GLib is still emitting "cancelled". The GDBus worker thread may be
	 * waiting for this emission to end with the connection lock held, to
	 * disconnect a method call made with the same cancellable, so nothing
	 * here may call into the connection (#2099). Drop the response now and
	 * close the request once the emission is over. */
	g_atomic_int_set(&call->cancelled, TRUE);

	source = g_idle_source_new();
	g_source_set_callback(source, close_cancelled_request, call, NULL);
	g_source_attach(source, call->context);
	g_source_unref(source);
}

static void on_response_received_cb(GDBusConnection *dbus_connection, const char *sender_name, const char *object_path,
				    const char *interface_name, const char *signal_name, GVariant *parameters,
				    void *user_data)
{
	UNUSED_PARAMETER(dbus_connection);
	UNUSED_PARAMETER(sender_name);
	UNUSED_PARAMETER(object_path);
	UNUSED_PARAMETER(interface_name);
	UNUSED_PARAMETER(signal_name);

	struct portal_signal_call *call = user_data;

	/* Cancelled: close_cancelled_request() frees the call. */
	if (g_atomic_int_get(&call->cancelled))
		return;

	if (call->callback)
		call->callback(parameters, call->user_data);

	portal_signal_call_free(call);
}

void portal_signal_subscribe(const char *path, GCancellable *cancellable, portal_signal_callback callback,
			     gpointer user_data)
{
	struct portal_signal_call *call;

	call = bzalloc(sizeof(struct portal_signal_call));
	call->request_path = bstrdup(path);
	call->callback = callback;
	call->user_data = user_data;
	call->context = g_main_context_ref_thread_default();
	call->cancellable = cancellable ? g_object_ref(cancellable) : NULL;
	call->cancelled_id = cancellable ? g_signal_connect(cancellable, "cancelled", G_CALLBACK(on_cancelled_cb), call)
					 : 0;
	call->signal_id = g_dbus_connection_signal_subscribe(
		portal_get_dbus_connection(), "org.freedesktop.portal.Desktop", "org.freedesktop.portal.Request",
		"Response", call->request_path, NULL, G_DBUS_SIGNAL_FLAGS_NO_MATCH_RULE, on_response_received_cb, call,
		NULL);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef REQUEST_PATH
#undef SESSION_PATH
