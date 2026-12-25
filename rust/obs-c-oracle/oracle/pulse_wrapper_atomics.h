/* MSVC has no GCC's __atomic builtins, and the PulseAudio wrapper is a GCC
 * translation unit forever: the C reference builds it on Linux and FreeBSD
 * only, from libobs/build/libobs.ported-pulse-wrapper+.h.c. The parity test runs one side at a
 * time on one thread, so a plain load and store of the failed-context
 * callback is the same computation there; this header lets the original C
 * (oracle/pulse_wrapper.c) compile under MSVC. GCC and Clang keep their own builtins. */

#pragma once

#if defined(_MSC_VER)
/* The GCC values are only ever passed straight back to the builtins. */
#define __ATOMIC_RELAXED 0
#define __ATOMIC_CONSUME 1
#define __ATOMIC_ACQUIRE 2
#define __ATOMIC_RELEASE 3
#define __ATOMIC_ACQ_REL 4
#define __ATOMIC_SEQ_CST 5

#define __atomic_load_n(ptr, order) (*(ptr))
#define __atomic_store_n(ptr, value, order) ((*(ptr)) = (value))
#endif
