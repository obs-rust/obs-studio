/* Precompiled header (BUILD.md) for the shared/media-playback unity groups
 * media-playback.core, .decode and .decode-ffmpeg. C. Every implementation
 * file in them includes this header and nothing else: the includes and macro
 * setup below are theirs, in group and file order. */

#pragma once

/* media-playback/decode.c, media-playback/decode-ffmpeg.c */
#include "media-playback/decode.h"

#include "media-playback/media-playback.h"
#include "media-playback/media.h"
#include <libavutil/mastering_display_metadata.h>

/* media-playback/media-playback.c */
#include "media-playback/cache.h"

/* media-playback/media.c */
#include <util/platform.h>

#include <assert.h>

#include "media-playback/network-timeout.h"
#include "media-playback/closest-format.h"
#include "media-playback/clock.h"
#include "media-playback/frame-format.h"
#include "media-playback/control.h"
#include "media-playback/open-options.h"
#include "media-playback/media-thread.h"
#include "media-playback/frame-pump.h"
#include "media-playback/frame-build.h"
#include "media-playback/open-seek.h"
#include "media-playback/media-glue.h"
#include "media-playback/media-life.h"

#include <libavdevice/avdevice.h>
#include <libavutil/imgutils.h>

/* media-playback/network-timeout.c */

#include <util/dstr.h>
