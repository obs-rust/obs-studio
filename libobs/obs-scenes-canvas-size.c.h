#include "libobs/build/libobs.pch.h"

/* canvas_getwidth() and canvas_getheight(), moved verbatim out of
 * obs-scene.c.h (#7348): the base size of the canvas behind a scene source's
 * weak canvas reference, 0 when that canvas is gone. scene_getwidth() and
 * scene_getheight() (obs-scene-size-fields.c.h) and get_scene_dimensions()
 * (obs-scenes-scene-dimensions-fields.c.h) reach them through the live
 * adapters of those files; obs-scene.c.h declares them. */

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
