/* Precompiled header (BUILD.md) for the libobs unity group
 * libobs.ported-video-mix-reuse. obs-video-mix-reuse.c needs the core
 * (obs-internal.h: the mix list and struct obs_core_video_mix with its view,
 * render space, base size and atomic texture_rendered), the match rule's
 * declaration (obs-video-copy-plan.h) and its own prototype, so the C oracle
 * and the C test can compile it against a fixture core. The implementation
 * file includes this header and nothing else. */

#pragma once

#include "obs-internal.h"
#include "obs-video-copy-plan.h"
#include "obs-video-mix-reuse.h"
