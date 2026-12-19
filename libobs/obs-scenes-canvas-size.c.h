#include "libobs/build/libobs.pch.h"

/* canvas_getwidth() and canvas_getheight(), moved verbatim out of
 * obs-scene.c.h (#7348), kept for the C reference (group
 * libobs.ported-scenes-canvas-size), where obs-scenes-canvas-size-entry.c.h
 * gives them the obs_scene_canvas_width_run() and
 * obs_scene_canvas_height_run() symbols. The hybrid runs the Rust port
 * (obs-scene::canvas_size) over obs-scenes-canvas-size-fields.c.h, whose
 * static wrappers keep the names for scene_getwidth(), scene_getheight() and
 * get_scene_dimensions(). */

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	uint32_t width = 0;

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(weak);
	if (canvas) {
		width = canvas->ovi.base_width;
		obs_canvas_release(canvas);
	}

	return width;
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	uint32_t height = 0;

	obs_canvas_t *canvas = obs_weak_canvas_get_canvas(weak);
	if (canvas) {
		height = canvas->ovi.base_height;
		obs_canvas_release(canvas);
	}

	return height;
}
