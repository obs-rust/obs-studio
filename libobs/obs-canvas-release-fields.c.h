#include "libobs/build/libobs.pch.h"

/* The destroy seam of the ported canvas strong release. The release's Rust
 * shim calls it where the original called obs_canvas_destroy(), so the unit
 * has one name for the deferred destroy even though that function is itself
 * Rust now (obs-canvas-lifecycle-fields.c.h). One call, nothing else. */
void obs_canvas_release_destroy(obs_canvas_t *canvas);
void obs_canvas_release_destroy(obs_canvas_t *canvas)
{
	obs_canvas_destroy(canvas);
}
