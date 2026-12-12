/* Test-only oracle for libobs/obs-video-free.c.h (#6478).
 *
 * Cargo tests link the Rust shims without libobs, so the C side of the module
 * has to exist here: the real field adapters, included straight from libobs so
 * they are the same code production compiles. obs_free_render_textures() is a
 * `static` in obs.c.h and gs_destroy() is the graphics subsystem's; neither has
 * a meaning without a device, so this file gives both the same name as quiet
 * stand-ins. No test reaches them — Tier 1 drives the safe core through its own
 * `Host` — they only answer the link. The `obs` global is the one
 * obs-video-reset-repoint.c defines. */

#include "libobs/build/libobs.pch.h"

static void obs_free_render_textures(struct obs_core_video_mix *video)
{
	UNUSED_PARAMETER(video);
}

void gs_destroy(graphics_t *graphics)
{
	UNUSED_PARAMETER(graphics);
}

#include "libobs/obs-video-free-fields.c.h"
