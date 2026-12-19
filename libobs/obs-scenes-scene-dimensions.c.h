#include "libobs/build/libobs.pch.h"

/* get_scene_dimensions(), moved verbatim out of obs-scene.c.h (#7264). It
 * answers the canvas size a scene item's relative coordinates are measured
 * against, for pos_from_absolute(), pos_to_absolute(), size_from_absolute(),
 * size_to_absolute(), item_canvas_scale(), item_relative_scale() and
 * obs_scene_add_internal() (the new item's scale_ref) in obs-scene.c.h,
 * which declares it with scene_getwidth(), scene_getheight() and the static
 * canvas_getwidth() and canvas_getheight() it calls. */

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
