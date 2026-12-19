#include "libobs/build/libobs.pch.h"

/* get_scene_dimensions(), moved verbatim out of obs-scene.c.h (#7264), kept
 * for the C reference (group libobs.ported-scenes-scene-dimensions), where
 * obs-scenes-scene-dimensions-entry.c.h gives it the
 * obs_scene_dimensions_run() symbol and its canvas reads. The hybrid runs the
 * Rust port (obs-scene::scene_dimensions) over
 * obs-scenes-scene-dimensions-fields.c.h, whose static wrapper keeps the name
 * for the coordinate conversions and obs_scene_add_internal() in
 * obs-scene.c.h. */

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	obs_scene_t *parent = item->parent;
	if (!parent || (parent->is_group && !parent->source->canvas)) {
		/* The main canvas has no mix until the first obs_reset_video()
		 * (#2253): 0x0 then, as scene_getwidth() and scene_getheight()
		 * answer for a scene. */
		const obs_canvas_t *canvas = obs->data.main_canvas;
		const struct obs_core_video_mix *mix = canvas ? canvas->mix : NULL;
		*x = mix ? (float)mix->ovi.base_width : 0.0f;
		*y = mix ? (float)mix->ovi.base_height : 0.0f;
	} else if (parent->is_group) {
		*x = (float)canvas_getwidth(parent->source->canvas);
		*y = (float)canvas_getheight(parent->source->canvas);
	} else {
		*x = (float)scene_getwidth(parent);
		*y = (float)scene_getheight(parent);
	}
}
