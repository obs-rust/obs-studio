/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * PulseAudio monitor device enumeration (#7058):
 * libobs.ported-pulse-enum-devices. C, the C reference, and
 * libobs.rust-pulse-enum-devices. C, the adapter the hybrid keeps. Every
 * implementation file in either group includes this header and nothing else:
 * the includes and macro setup below are theirs, in group and file order. */

#pragma once

/* audio-monitoring/pulse/pulseaudio-enum-devices.c */
#include <obs-internal.h>
#include "audio-monitoring/pulse/pulseaudio-wrapper.h"
#include "audio-monitoring/pulse/pulseaudio-enum-devices-adapter.h"
