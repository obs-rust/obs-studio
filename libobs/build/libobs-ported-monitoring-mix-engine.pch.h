/* Precompiled header (BUILD.md) for libobs.ported-monitoring-mix-engine. C.
 * Compiled only for libobs-c-reference; hybrid libobs links the Rust shims
 * from rust/obs-audio-monitoring. */

#pragma once

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include "libobs/audio-monitoring/monitoring-mix.h"
#include "libobs/util/bmem.h"
#include "libobs/util/darray.h"
#include "libobs/util/deque.h"
#include "libobs/util/spsc-fifo.h"
