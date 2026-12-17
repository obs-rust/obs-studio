/* Precompiled header (BUILD.md) for the two libobs unity groups of the
 * CoreAudio audio monitor (#7071): libobs.ported-coreaudio-output. C, the C
 * reference, and libobs.rust-coreaudio-output. C, the adapter the hybrid
 * keeps. Every implementation file in either group includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. The oracle shadows the Apple headers with its fakes so both
 * groups compile on every host. */

#pragma once

/* audio-monitoring/osx/coreaudio-output.c */
#include <AudioUnit/AudioUnit.h>
#include <AudioToolbox/AudioQueue.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreFoundation/CFString.h>

#include "obs-internal.h"

#include "audio-monitoring/monitoring-mix.h"
#include "audio-monitoring/osx/coreaudio-output-monitor.h"
#include "audio-monitoring/osx/coreaudio-output-adapter.h"
#include "audio-monitoring/osx/coreaudio-pacing.h"
#include "audio-monitoring/osx/mac-helpers.h"
#include "media-io/audio-resampler.h"
#include "util/deque.h"
#include "util/spsc-fifo.h"
#include "util/threading.h"
#include "util/platform.h"
#include "util/darray.h"
