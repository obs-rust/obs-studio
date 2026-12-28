/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-pulse-wrapper (ENABLE_PULSEAUDIO, Linux and FreeBSD):
 * audio-monitoring/pulse/pulseaudio-wrapper.c alone. The implementation file
 * includes this header and nothing else. */

#pragma once

#include <pthread.h>

#include <pulse/thread-mainloop.h>

#include <util/base.h>
#include <obs.h>

#include "audio-monitoring/pulse/pulseaudio-monitor-format.h"
#include "audio-monitoring/pulse/pulseaudio-wrapper.h"
