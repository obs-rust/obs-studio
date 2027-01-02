/* Precompiled header (BUILD.md) for the shared/media-playback unity groups
 * media-playback.cache. C. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* media-playback/cache.c */
#include <media-io/audio-io.h>
#include <util/platform.h>

#include "media-playback/media-playback.h"
#include "media-playback/cache.h"
#include "media-playback/cache-thread.h"
#include "media-playback/cache-life.h"
#include "media-playback/frame-pump.h"
#include "media-playback/clock.h"
#include "media-playback/media.h"
