#include "libobs/build/libobs.pch.h"

/* The internal-reset seam of the ported obs_canvas_reset_video() entry. Its
 * Rust shim asks for the internal reset by this name, so the original's
 * unchanged call and the shim's reach the same function even though that
 * function is itself Rust now (obs-canvas-lifecycle-fields.c.h). One call,
 * nothing else. */
bool obs_canvas_reset_video_internal_entry(obs_canvas_t *canvas, struct obs_video_info *ovi);
bool obs_canvas_reset_video_internal_entry(obs_canvas_t *canvas, struct obs_video_info *ovi)
{
	return obs_canvas_reset_video_internal(canvas, ovi);
}
