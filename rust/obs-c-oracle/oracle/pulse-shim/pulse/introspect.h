/* Test-only stand-in for libpulse's <pulse/introspect.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed, else pa_server_info (the wrapper reads its default sink name)
 * and the five queries. The sink and source infos are opaque: the stand-in
 * never makes one, so only their pointers cross. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/introspect.h>)
#include_next <pulse/introspect.h>
#define OBS_ORACLE_PULSE_INTROSPECT_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_INTROSPECT_REAL
#include <stdint.h>

#include <pulse/channelmap.h>
#include <pulse/context.h>
#include <pulse/def.h>
#include <pulse/sample.h>

typedef struct pa_sink_info pa_sink_info;
typedef struct pa_source_info pa_source_info;

typedef struct pa_server_info {
	const char *user_name;
	const char *host_name;
	const char *server_name;
	const char *server_version;
	const char *default_sink_name;
	const char *default_source_name;
	uint32_t cookie;
	pa_sample_spec sample_spec;
} pa_server_info;

typedef void (*pa_sink_info_cb_t)(pa_context *c, const pa_sink_info *i, int eol, void *userdata);
typedef void (*pa_source_info_cb_t)(pa_context *c, const pa_source_info *i, int eol, void *userdata);
typedef void (*pa_server_info_cb_t)(pa_context *c, const pa_server_info *i, void *userdata);

pa_operation *pa_context_get_sink_info_list(pa_context *c, pa_sink_info_cb_t cb, void *userdata);
pa_operation *pa_context_get_sink_info_by_name(pa_context *c, const char *name, pa_sink_info_cb_t cb, void *userdata);
pa_operation *pa_context_get_source_info_list(pa_context *c, pa_source_info_cb_t cb, void *userdata);
pa_operation *pa_context_get_source_info_by_name(pa_context *c, const char *name, pa_source_info_cb_t cb,
						 void *userdata);
pa_operation *pa_context_get_server_info(pa_context *c, pa_server_info_cb_t cb, void *userdata);
#endif
