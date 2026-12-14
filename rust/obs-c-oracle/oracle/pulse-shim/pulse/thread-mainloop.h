/* Test-only stand-in for libpulse's <pulse/thread-mainloop.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter
 * (oracle/pulse_wrapper_adapter.c), so cargo test needs no libpulse headers.
 *
 * Where the real header is installed (GCC and Clang see it with
 * __has_include_next), it is used instead and nothing below is defined. The
 * oracle then declares against libpulse's own prototypes and links the
 * stand-in implementation in oracle/pulse_wrapper_shim.c, so that the two
 * sides of the parity test see the same fake server either way. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/thread-mainloop.h>)
#include_next <pulse/thread-mainloop.h>
#define OBS_ORACLE_PULSE_THREAD_MAINLOOP_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_THREAD_MAINLOOP_REAL
typedef struct pa_threaded_mainloop pa_threaded_mainloop;
typedef struct pa_mainloop_api pa_mainloop_api;

pa_threaded_mainloop *pa_threaded_mainloop_new(void);
void pa_threaded_mainloop_free(pa_threaded_mainloop *m);
int pa_threaded_mainloop_start(pa_threaded_mainloop *m);
void pa_threaded_mainloop_stop(pa_threaded_mainloop *m);
void pa_threaded_mainloop_lock(pa_threaded_mainloop *m);
void pa_threaded_mainloop_unlock(pa_threaded_mainloop *m);
void pa_threaded_mainloop_wait(pa_threaded_mainloop *m);
void pa_threaded_mainloop_signal(pa_threaded_mainloop *m, int wait_for_accept);
void pa_threaded_mainloop_accept(pa_threaded_mainloop *m);
pa_mainloop_api *pa_threaded_mainloop_get_api(pa_threaded_mainloop *m);
#endif
