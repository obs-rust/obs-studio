/* Test-only oracle for libobs/obs-video-gpu-conversion.c.h (#6462).
 *
 * Cargo tests link the Rust shims without libobs, so the two C sides of the
 * module have to exist here: the real mix field adapters, included straight
 * from libobs so they are the same code production compiles, and the calls
 * no Rust port answers yet, as quiet no-ops. The graphics and media-io
 * textures, probes and video info come from the obs-graphics and
 * obs-media-io shims, which already define them. Tier 1 drives the safe core
 * through its own `Host`, so nothing here is called by a test; the stand-ins
 * only answer the link and report no surface rather than pretending to make
 * one. */

#include "libobs/obs-video-gpu-conversion-fields.c.h"

/* graphics.c stays C: cargo tests have no device, so a staging surface is
 * never made. */
gs_stagesurf_t *gs_stagesurface_create(uint32_t width, uint32_t height, enum gs_color_format color_format);
gs_stagesurf_t *gs_stagesurface_create(uint32_t width, uint32_t height, enum gs_color_format color_format)
{
	UNUSED_PARAMETER(width);
	UNUSED_PARAMETER(height);
	UNUSED_PARAMETER(color_format);
	return NULL;
}

void gs_stagesurface_destroy(gs_stagesurf_t *stagesurf);
void gs_stagesurface_destroy(gs_stagesurf_t *stagesurf)
{
	UNUSED_PARAMETER(stagesurf);
}

/* Windows adds the encode staging in obs-windows.c.h. */
bool obs_host_init_encode_copy_surface(struct obs_core_video_mix *video, uint32_t width, uint32_t height, size_t i);
bool obs_host_init_encode_copy_surface(struct obs_core_video_mix *video, uint32_t width, uint32_t height, size_t i)
{
	UNUSED_PARAMETER(video);
	UNUSED_PARAMETER(width);
	UNUSED_PARAMETER(height);
	UNUSED_PARAMETER(i);
	return true;
}
