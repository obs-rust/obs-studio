#include "libobs/build/libobs.pch.h"

/* The reads of scene_getwidth() and scene_getheight(), the get_width and
 * get_height callbacks of scene_info and group_info. The Rust core decides
 * which size answers, in the original's order; C keeps the scene's fields,
 * the atomic size loads (the static scene_load_cx() and scene_load_cy() of
 * obs-scene.c.h, later in this unity group), the weak canvas read (the static
 * canvas_getwidth() and canvas_getheight() there, which get_scene_dimensions()
 * also calls) and the main canvas mix, so no layout is mirrored. The original
 * in the reference-only group reaches the static ones through
 * obs_scene_size_load_cx() and the others here (obs-scene-size-support.c.h).
 * (#6289) */
static inline uint32_t scene_load_cx(const struct obs_scene *scene);
static inline uint32_t scene_load_cy(const struct obs_scene *scene);
static uint32_t canvas_getwidth(obs_weak_canvas_t *weak);
static uint32_t canvas_getheight(obs_weak_canvas_t *weak);

bool obs_scene_size_custom(obs_scene_t *scene);
uint32_t obs_scene_size_load_cx(const obs_scene_t *scene);
uint32_t obs_scene_size_load_cy(const obs_scene_t *scene);
obs_weak_canvas_t *obs_scene_size_canvas(obs_scene_t *scene);
void obs_scene_size_canvas_release(obs_weak_canvas_t *weak);
uint32_t obs_scene_size_canvas_width(obs_weak_canvas_t *weak);
uint32_t obs_scene_size_canvas_height(obs_weak_canvas_t *weak);
bool obs_scene_size_main_mix(void);
uint32_t obs_scene_size_main_width(void);
uint32_t obs_scene_size_main_height(void);

bool obs_scene_size_custom(obs_scene_t *scene)
{
	return os_atomic_load_bool(&scene->custom_size);
}

uint32_t obs_scene_size_load_cx(const obs_scene_t *scene)
{
	return scene_load_cx(scene);
}

uint32_t obs_scene_size_load_cy(const obs_scene_t *scene)
{
	return scene_load_cy(scene);
}

/* A weak reference of the caller's own, which obs_scene_size_canvas_release()
 * drops: the source's can go at any time (#7743). */
obs_weak_canvas_t *obs_scene_size_canvas(obs_scene_t *scene)
{
	return obs_source_canvas_getter_weak(scene->source);
}

void obs_scene_size_canvas_release(obs_weak_canvas_t *weak)
{
	obs_weak_canvas_release(weak);
}

uint32_t obs_scene_size_canvas_width(obs_weak_canvas_t *weak)
{
	return canvas_getwidth(weak);
}

uint32_t obs_scene_size_canvas_height(obs_weak_canvas_t *weak)
{
	return canvas_getheight(weak);
}

bool obs_scene_size_main_mix(void)
{
	return obs->data.main_canvas->mix != NULL;
}

uint32_t obs_scene_size_main_width(void)
{
	return obs->data.main_canvas->mix->ovi.base_width;
}

uint32_t obs_scene_size_main_height(void)
{
	return obs->data.main_canvas->mix->ovi.base_height;
}
