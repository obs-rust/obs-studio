#include "libobs/build/libobs.pch.h"

/* scene_getwidth() and scene_getheight(), the get_width and get_height
 * callbacks of scene_info and group_info, moved verbatim from obs-scene.c.h
 * (#6289). They are no longer static, so scene_info, group_info,
 * get_scene_dimensions() and scene_size_changed() in obs-scene.c.h, which
 * declares them, can name them from another group. scene_load_cx(),
 * scene_load_cy(), canvas_getwidth() and canvas_getheight() stay in
 * obs-scene.c.h, later in this unity group. */
static inline uint32_t scene_load_cx(const struct obs_scene *scene);
static inline uint32_t scene_load_cy(const struct obs_scene *scene);
static uint32_t canvas_getwidth(obs_weak_canvas_t *weak);
static uint32_t canvas_getheight(obs_weak_canvas_t *weak);

uint32_t scene_getwidth(void *data);
uint32_t scene_getwidth(void *data)
{
	obs_scene_t *scene = data;
	if (os_atomic_load_bool(&scene->custom_size))
		return scene_load_cx(scene);
	if (scene->source->canvas)
		return canvas_getwidth(scene->source->canvas);
	if (obs->data.main_canvas->mix)
		return obs->data.main_canvas->mix->ovi.base_width;
	return 0;
}

uint32_t scene_getheight(void *data);
uint32_t scene_getheight(void *data)
{
	obs_scene_t *scene = data;
	if (os_atomic_load_bool(&scene->custom_size))
		return scene_load_cy(scene);
	if (scene->source->canvas)
		return canvas_getheight(scene->source->canvas);
	if (obs->data.main_canvas->mix)
		return obs->data.main_canvas->mix->ovi.base_height;
	return 0;
}
