/* Precompiled header (BUILD.md) for the plugins/obs-outputs unity group
 * obs-outputs.mp4-c-reference. C. Every implementation file in it includes this
 * header and nothing else: the includes and macro setup below are theirs, in
 * group and file order. */

#pragma once

/* outputs-mp4-c-reference.c */
#include "rust/obs-c-oracle/legacy/obs-outputs-mp4-mux-internal.h"
#include "plugins/obs-outputs/outputs-mux.h"

#include <obs.h>
#include <util/array-serializer.h>
#include <util/dstr.h>

#include <assert.h>
#include <stdarg.h>
#include <string.h>

/* outputs-mp4-queues-c-reference.c */
#include <util/deque.h>
#include <util/util_uint64.h>
