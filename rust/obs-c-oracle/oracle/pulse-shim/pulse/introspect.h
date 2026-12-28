/* Test-only stand-in for libpulse's <pulse/introspect.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter, and for
 * the device enumeration oracle (oracle/pulse_enum_devices.c). As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed, else pa_server_info (the wrapper reads its default sink name),
 * pa_sink_info's name and description (the enumeration's callback reads both)
 * and the five queries. pa_source_info stays opaque: the stand-in never makes
 * one, so only its pointer crosses. */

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

/* The two fields the enumeration's callback reads, in libpulse's own order
 * (name first, description third): oracle/pulse_wrapper_shim.c fills them by
 * name after zeroing the struct, so the rest of the layout does not matter. */
typedef struct pa_sink_info {
	const char *name;
	uint32_t index;
	const char *description;
	pa_sample_spec sample_spec;
	pa_channel_map channel_map;
} pa_sink_info;
typedef struct pa_source_info pa_source_info;

typedef struct pa_server_info {
	const char *user_name;
	const char *host_name;
	const char *server_version;
	const char *server_name;
	pa_sample_spec sample_spec;
	const char *default_sink_name;
	const char *default_source_name;
	uint32_t cookie;
	pa_channel_map channel_map;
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
