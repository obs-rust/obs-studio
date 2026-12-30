/* Test-only stand-in for libpulse's <pulse/operation.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/operation.h>)
#include_next <pulse/operation.h>
#define OBS_ORACLE_PULSE_OPERATION_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_OPERATION_REAL
#include <pulse/def.h>

typedef struct pa_operation pa_operation;

pa_operation_state_t pa_operation_get_state(const pa_operation *o);
void pa_operation_unref(pa_operation *o);
void pa_operation_cancel(pa_operation *o);
#endif
