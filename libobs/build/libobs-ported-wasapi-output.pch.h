/* Precompiled header (BUILD.md) for the two libobs unity groups of the Windows
 * WASAPI audio monitor (#6800): libobs.ported-wasapi-output. C, the C
 * reference of the lifecycle half, and libobs.rust-wasapi-output. C, the C
 * half the hybrid keeps. Every implementation file in either group includes
 * this header and nothing else: the includes and macro setup below are theirs,
 * in group and file order. */

#pragma once

#include "obs-internal.h"

#include "audio-monitoring/win32/wasapi-output.h"
#include "audio-monitoring/win32/wasapi-output-monitor.h"
#include "audio-monitoring/win32/wasapi-output-adapter.h"

#include "audio-monitoring/monitor-delay.h"
#include "audio-monitoring/monitor-speaker-layout.h"
#include "audio-monitoring/monitor-video-sync.h"
#include "obs-host/monitoring-mix.h"
#include "media-io/audio-resampler.h"
#include "util/deque.h"
#include "util/platform.h"
#include "util/darray.h"
#include "util/util_uint64.h"
