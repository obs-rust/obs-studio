/* Test-only stand-in for libpulse's <pulse/subscribe.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed. The subscribe callback and call live in <pulse/context.h>. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/subscribe.h>)
#include_next <pulse/subscribe.h>
#define OBS_ORACLE_PULSE_SUBSCRIBE_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_SUBSCRIBE_REAL
#include <pulse/context.h>
#include <pulse/def.h>
#endif
