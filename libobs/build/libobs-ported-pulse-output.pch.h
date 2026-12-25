/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-pulse-output, the C reference of the PulseAudio audio monitor
 * (#7072). Every implementation file in the group includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

#include "obs-internal.h"
#include "util/util_uint64.h"
#include "audio-monitoring/pulse/pulseaudio-monitor-format.h"
#include "audio-monitoring/pulse/pulseaudio-monitor-steps.h"
#include "audio-monitoring/pulse/pulseaudio-stream-flags.h"

#include <pulse/timeval.h>

/* audio-monitoring/pulse/pulseaudio-output-adapter.c */
#include <pthread.h>

#include <pulse/thread-mainloop.h>

#include <util/base.h>
#include <obs.h>

/* audio-monitoring/pulse/pulseaudio-output.c */
#include "audio-monitoring/pulse/pulseaudio-output-monitor.h"
#include "audio-monitoring/pulse/pulseaudio-output-adapter.h"
