/* Test-only stand-in for libpulse's <pulse/context.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed, else the calls the wrapper makes, with libpulse's prototypes. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/context.h>)
#include_next <pulse/context.h>
#define OBS_ORACLE_PULSE_CONTEXT_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_CONTEXT_REAL
#include <stdint.h>

#include <pulse/def.h>
#include <pulse/operation.h>
#include <pulse/proplist.h>
#include <pulse/thread-mainloop.h>

typedef struct pa_context pa_context;
/* libpulse defines it in <pulse/def.h>; pa_context_connect() only passes it on. */
typedef struct pa_spawn_api pa_spawn_api;

typedef void (*pa_context_notify_cb_t)(pa_context *c, void *userdata);
typedef void (*pa_context_success_cb_t)(pa_context *c, int success, void *userdata);
typedef void (*pa_context_subscribe_cb_t)(pa_context *c, pa_subscription_event_type_t t, uint32_t idx, void *userdata);

pa_context *pa_context_new_with_proplist(pa_mainloop_api *mainloop, const char *name, const pa_proplist *proplist);
void pa_context_unref(pa_context *c);
int pa_context_connect(pa_context *c, const char *server, pa_context_flags_t flags, const pa_spawn_api *api);
void pa_context_disconnect(pa_context *c);
pa_context_state_t pa_context_get_state(const pa_context *c);
int pa_context_errno(const pa_context *c);
void pa_context_set_state_callback(pa_context *c, pa_context_notify_cb_t cb, void *userdata);
void pa_context_set_subscribe_callback(pa_context *c, pa_context_subscribe_cb_t cb, void *userdata);
pa_operation *pa_context_subscribe(pa_context *c, pa_subscription_mask_t m, pa_context_success_cb_t cb, void *userdata);
#endif
