/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * CoreAudio monitor device enumeration (#7068):
 * libobs.ported-coreaudio-enum-devices. C, the C reference, and
 * libobs.rust-coreaudio-enum-devices. C, the adapter the hybrid keeps. Every
 * implementation file in either group includes this header and nothing else:
 * the includes and macro setup below are theirs, in group and file order.
 * The oracle shadows the two Apple headers with its fakes so both groups
 * compile on every host. */

#pragma once

/* audio-monitoring/osx/coreaudio-enum-devices.c */
#include <CoreFoundation/CFString.h>
#include <CoreAudio/CoreAudio.h>

#include "obs-internal.h"
#include "util/dstr.h"
#include "util/apple/cfstring-utils.h"

#include "audio-monitoring/osx/mac-helpers.h"
#include "audio-monitoring/osx/coreaudio-enum-devices-adapter.h"
