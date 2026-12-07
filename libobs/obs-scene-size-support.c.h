#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-scene.c.h that the original
 * scene_getwidth() and scene_getheight() call, for the C reference's
 * isolated group libobs.ported-scene-size (#6289). They forward to the live
 * adapter obs-scene-size-fields.c.h in libobs.core-source, which calls the
 * helpers themselves, so the original runs the same code as before. */
uint32_t obs_scene_size_load_cx(const obs_scene_t *scene);
uint32_t obs_scene_size_load_cy(const obs_scene_t *scene);
uint32_t obs_scene_size_canvas_width(obs_weak_canvas_t *weak);
uint32_t obs_scene_size_canvas_height(obs_weak_canvas_t *weak);

static inline uint32_t scene_load_cx(const struct obs_scene *scene)
{
	return obs_scene_size_load_cx(scene);
}

static inline uint32_t scene_load_cy(const struct obs_scene *scene)
{
	return obs_scene_size_load_cy(scene);
}

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	return obs_scene_size_canvas_width(weak);
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	return obs_scene_size_canvas_height(weak);
}
