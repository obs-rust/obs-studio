#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_dimensions_run(), which the static
 * get_scene_dimensions() of obs-scenes-scene-dimensions-fields.c.h calls: the
 * original static of obs-scenes-scene-dimensions.c.h, later in this group
 * (#7264). The hybrid's is the Rust one. The original's scene size callbacks
 * are scene_getwidth() and scene_getheight() (C in the reference), and its
 * static canvas_getwidth() and canvas_getheight() of obs-scene.c.h forward to
 * the live adapter, which calls them, so the original runs the same code as
 * before. */
void obs_scene_dimensions_run(const obs_sceneitem_t *item, float *x, float *y);

uint32_t scene_getwidth(void *data);
uint32_t scene_getheight(void *data);
uint32_t obs_scene_dimensions_canvas_width(obs_weak_canvas_t *weak);
uint32_t obs_scene_dimensions_canvas_height(obs_weak_canvas_t *weak);

static uint32_t canvas_getwidth(obs_weak_canvas_t *weak)
{
	return obs_scene_dimensions_canvas_width(weak);
}

static uint32_t canvas_getheight(obs_weak_canvas_t *weak)
{
	return obs_scene_dimensions_canvas_height(weak);
}

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y);

void obs_scene_dimensions_run(const obs_sceneitem_t *item, float *x, float *y)
{
	get_scene_dimensions(item, x, y);
}
