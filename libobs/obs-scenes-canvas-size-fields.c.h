#include "libobs/build/libobs.pch.h"

/* The reads of canvas_getwidth() and canvas_getheight() (#7348), which the
 * Rust obs_scene_canvas_width_run() and obs_scene_canvas_height_run() decide
 * over; C keeps the weak canvas upgrade, the release and the canvas's base
 * size, so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * The statics stay here for scene_getwidth(), scene_getheight() and
 * get_scene_dimensions(), whose adapters (obs-scene-size-fields.c.h,
 * obs-scenes-scene-dimensions-fields.c.h) and obs-scene.c.h declare them. The
 * C reference's obs-scenes-canvas-size-entry.c.h gives the originals the same
 * symbols. */
uint32_t obs_scene_canvas_width_run(obs_weak_canvas_t *weak);
uint32_t obs_scene_canvas_height_run(obs_weak_canvas_t *weak);

obs_canvas_t *obs_scene_canvas_size_upgrade(obs_weak_canvas_t *weak);
uint32_t obs_scene_canvas_size_base_width(const obs_canvas_t *canvas);
uint32_t obs_scene_canvas_size_base_height(const obs_canvas_t *canvas);
void obs_scene_canvas_size_release(obs_canvas_t *canvas);

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	return obs_scene_canvas_width_run(weak);
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	return obs_scene_canvas_height_run(weak);
}

obs_canvas_t *obs_scene_canvas_size_upgrade(obs_weak_canvas_t *weak)
{
	return obs_weak_canvas_get_canvas(weak);
}

uint32_t obs_scene_canvas_size_base_width(const obs_canvas_t *canvas)
{
	return canvas->ovi.base_width;
}

uint32_t obs_scene_canvas_size_base_height(const obs_canvas_t *canvas)
{
	return canvas->ovi.base_height;
}

void obs_scene_canvas_size_release(obs_canvas_t *canvas)
{
	obs_canvas_release(canvas);
}
