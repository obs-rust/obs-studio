#include "libobs/build/libobs.pch.h"

/* The reads of get_scene_dimensions() (#7264), which the Rust
 * obs_scene_dimensions_run() decides over; C keeps the item's parent, the
 * scene's group flag and weak canvas reference, the main canvas mix and its
 * base size, the weak canvas reads (the static canvas_getwidth() and
 * canvas_getheight() of obs-scene.c.h, earlier in this unity group) and the
 * scene size callbacks scene_getwidth() and scene_getheight(), so no layout
 * is mirrored. Hidden in libobs: not EXPORT.
 *
 * The static stays here for the conversions and obs_scene_add_internal() in
 * obs-scene.c.h, which declare it. The C reference's
 * obs-scenes-scene-dimensions-entry.c.h gives the original the same symbol
 * and reaches the canvas reads through obs_scene_dimensions_canvas_width()
 * and obs_scene_dimensions_canvas_height() here. */
uint32_t scene_getwidth(void *data);
uint32_t scene_getheight(void *data);
static uint32_t canvas_getwidth(obs_weak_canvas_t *weak);
static uint32_t canvas_getheight(obs_weak_canvas_t *weak);

void obs_scene_dimensions_run(const obs_sceneitem_t *item, float *x, float *y);

obs_scene_t *obs_scene_dimensions_parent(const obs_sceneitem_t *item);
bool obs_scene_dimensions_is_group(const obs_scene_t *scene);
obs_weak_canvas_t *obs_scene_dimensions_canvas(const obs_scene_t *scene);
void obs_scene_dimensions_canvas_release(obs_weak_canvas_t *weak);
const struct obs_core_video_mix *obs_scene_dimensions_main_mix(void);
uint32_t obs_scene_dimensions_mix_width(const struct obs_core_video_mix *mix);
uint32_t obs_scene_dimensions_mix_height(const struct obs_core_video_mix *mix);
uint32_t obs_scene_dimensions_canvas_width(obs_weak_canvas_t *weak);
uint32_t obs_scene_dimensions_canvas_height(obs_weak_canvas_t *weak);
uint32_t obs_scene_dimensions_scene_width(obs_scene_t *scene);
uint32_t obs_scene_dimensions_scene_height(obs_scene_t *scene);

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	obs_scene_dimensions_run(item, x, y);
}

obs_scene_t *obs_scene_dimensions_parent(const obs_sceneitem_t *item)
{
	return item->parent;
}

bool obs_scene_dimensions_is_group(const obs_scene_t *scene)
{
	return scene->is_group;
}

/* A weak reference of the caller's own, which
 * obs_scene_dimensions_canvas_release() drops: the source's can go at any time
 * (#7743). */
obs_weak_canvas_t *obs_scene_dimensions_canvas(const obs_scene_t *scene)
{
	return obs_source_canvas_getter_weak(scene->source);
}

void obs_scene_dimensions_canvas_release(obs_weak_canvas_t *weak)
{
	obs_weak_canvas_release(weak);
}

const struct obs_core_video_mix *obs_scene_dimensions_main_mix(void)
{
	const obs_canvas_t *canvas = obs->data.main_canvas;
	return canvas ? canvas->mix : NULL;
}

uint32_t obs_scene_dimensions_mix_width(const struct obs_core_video_mix *mix)
{
	return mix->ovi.base_width;
}

uint32_t obs_scene_dimensions_mix_height(const struct obs_core_video_mix *mix)
{
	return mix->ovi.base_height;
}

uint32_t obs_scene_dimensions_canvas_width(obs_weak_canvas_t *weak)
{
	return canvas_getwidth(weak);
}

uint32_t obs_scene_dimensions_canvas_height(obs_weak_canvas_t *weak)
{
	return canvas_getheight(weak);
}

uint32_t obs_scene_dimensions_scene_width(obs_scene_t *scene)
{
	return scene_getwidth(scene);
}

uint32_t obs_scene_dimensions_scene_height(obs_scene_t *scene)
{
	return scene_getheight(scene);
}
