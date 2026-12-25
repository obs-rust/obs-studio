#include "libobs/build/libobs.pch.h"

/* The reads of canvas_getwidth() and canvas_getheight() (#7348), which the
 * Rust obs_scene_canvas_width_run() and obs_scene_canvas_height_run() decide
 * over; C keeps the weak reference's count and the canvas's base size, so no
 * layout is mirrored. The reads take no strong reference (#7763): Rust calls
 * them inside its size gate, which obs_canvas_destroy() waits for. Hidden in
 * libobs: not EXPORT.
 *
 * The statics stay here for scene_getwidth(), scene_getheight() and
 * get_scene_dimensions(), whose adapters (obs-scene-size-fields.c.h,
 * obs-scenes-scene-dimensions-fields.c.h) and obs-scene.c.h declare them. The
 * C reference's obs-scenes-canvas-size-entry.c.h gives the originals the same
 * symbols. */
uint32_t obs_scene_canvas_width_run(obs_weak_canvas_t *weak);
uint32_t obs_scene_canvas_height_run(obs_weak_canvas_t *weak);

const obs_canvas_t *obs_scene_canvas_size_live(obs_weak_canvas_t *weak);
uint32_t obs_scene_canvas_size_base_width(const obs_canvas_t *canvas);
uint32_t obs_scene_canvas_size_base_height(const obs_canvas_t *canvas);

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	return obs_scene_canvas_width_run(weak);
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	return obs_scene_canvas_height_run(weak);
}

/* The canvas while it has an owner, NULL after that or for NULL. */
const obs_canvas_t *obs_scene_canvas_size_live(obs_weak_canvas_t *weak)
{
	return obs_weak_object_expired((obs_weak_object_t *)weak) ? NULL : weak->canvas;
}

uint32_t obs_scene_canvas_size_base_width(const obs_canvas_t *canvas)
{
	return canvas->ovi.base_width;
}

uint32_t obs_scene_canvas_size_base_height(const obs_canvas_t *canvas)
{
	return canvas->ovi.base_height;
}
