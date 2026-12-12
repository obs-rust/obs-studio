/* Test-only oracle for libobs/obs-video-reset.c.h (#6469).
 *
 * Cargo tests link the Rust shims without libobs, so the C side of the module
 * has to exist here: the real field adapters, included straight from libobs
 * so they are the same code production compiles. The five video steps they
 * call are `static` in obs.c.h, and obs_free_canvas_mixes() is still C
 * (obs-canvas.c.h); all six have no meaning without a device, so this file
 * gives them the same names as quiet stand-ins. No test reaches them — Tier 1
 * drives the safe core through its own `Host` — they only answer the link.
 * The `obs` global is the one obs-video-reset-repoint.c defines. */

#include "libobs/build/libobs.pch.h"

extern struct obs_core *obs;

static int obs_init_graphics(struct obs_video_info *ovi)
{
	UNUSED_PARAMETER(ovi);
	return OBS_VIDEO_FAIL;
}

static void obs_free_graphics(void) {}

static int obs_init_video(struct obs_video_info *ovi)
{
	UNUSED_PARAMETER(ovi);
	return OBS_VIDEO_FAIL;
}

static void stop_video(void) {}

static void obs_free_video(void) {}

void obs_free_canvas_mixes(void) {}

#include "libobs/obs-video-reset-fields.c.h"
