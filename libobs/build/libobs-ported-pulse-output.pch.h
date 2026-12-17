/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * PulseAudio audio monitor (#7072): libobs.ported-pulse-output. C, the C
 * reference of audio-monitoring/pulse/pulseaudio-output.c, and
 * libobs.rust-pulse-output. C, the adapter the hybrid keeps. Every
 * implementation file in either group includes this header and nothing else:
 * the includes and macro setup below are theirs, in group and file order. */

#pragma once

#include "obs-internal.h"
#include "util/util_uint64.h"
#include "audio-monitoring/pulse/pulseaudio-monitor-format.h"
#include "audio-monitoring/pulse/pulseaudio-monitor-steps.h"
#include "audio-monitoring/pulse/pulseaudio-stream-flags.h"

#include <pulse/timeval.h>

/* Shared by the group. */
#include <pthread.h>

#include <pulse/thread-mainloop.h>

#include <util/base.h>
#include <obs.h>

/* audio-monitoring/pulse/pulseaudio-output.c */
#include "audio-monitoring/pulse/pulseaudio-output-monitor.h"
#include "audio-monitoring/pulse/pulseaudio-output-adapter.h"
