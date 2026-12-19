#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_canvas_width_run() and
 * obs_scene_canvas_height_run(), which the static canvas_getwidth() and
 * canvas_getheight() of obs-scenes-canvas-size-fields.c.h call: the original
 * statics of obs-scenes-canvas-size.c.h, later in this group (#7348). The
 * hybrid's are the Rust ones. */
uint32_t obs_scene_canvas_width_run(obs_weak_canvas_t *weak);
uint32_t obs_scene_canvas_height_run(obs_weak_canvas_t *weak);

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak);
static uint32_t canvas_getheight(obs_weak_canvas_t *weak);

uint32_t obs_scene_canvas_width_run(obs_weak_canvas_t *weak)
{
	return canvas_getwidth(weak);
}

uint32_t obs_scene_canvas_height_run(obs_weak_canvas_t *weak)
{
	return canvas_getheight(weak);
}
