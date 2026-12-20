/* Test-only stand-in for libpulse's <pulse/timeval.h>, for the PulseAudio
 * output monitor oracle and adapter. Where the real header is installed it
 * is used; otherwise only pa_timeval_age() and struct timeval are defined. */

#pragma once

#if defined(__GNUC__)
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/timeval.h>)
#include_next <pulse/timeval.h>
#define OBS_ORACLE_PULSE_TIMEVAL_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_TIMEVAL_REAL
#include <pulse/sample.h>

#if defined(_WIN32)
/* The Windows SDK declares struct timeval in <winsock2.h> and marks it with
 * _WINSOCKAPI_; mingw-w64 declares it in <_timeval.h> (reached through
 * <time.h>) and marks it with _TIMEVAL_DEFINED. */
#if !defined(_WINSOCKAPI_) && !defined(_TIMEVAL_DEFINED)
struct timeval {
	long tv_sec;
	long tv_usec;
};
#endif
#else
#include <sys/time.h>
#endif

pa_usec_t pa_timeval_age(const struct timeval *tv);
#endif
