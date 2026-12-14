/* Precompiled header (BUILD.md) for the shared/obs-tiny-nv12-scale unity groups
 * tiny-nv12-scale.core. C. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* tiny-nv12-scale.c */
#include <string.h>
#include "tiny-nv12-scale.h"

#if !defined(NV12_DISABLE_SIMD) && (defined(__SSE2__) || defined(_M_X64) || (defined(_M_IX86_FP) && _M_IX86_FP >= 2))
#define NV12_SSE2
#include <immintrin.h>
#endif
