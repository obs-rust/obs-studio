/* Precompiled header (BUILD.md) for the plugins/obs-ffmpeg/ffmpeg-mux unity group
 * ffmpeg-mux.adapter. C. Every implementation file in it includes this header and
 * nothing else. */

#pragma once

/* mux-ffmpeg.c */
#include <errno.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "plugins/obs-ffmpeg/ffmpeg-mux/mux-ffmpeg.h"

#include <util/bmem.h>
#include <util/curl/curl-helper.h>
#include <util/dstr.h>
#include <util/platform.h>
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/mastering_display_metadata.h>
