#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_load() and obs_scene_load_item(), which the
 * static scene_load() and scene_load_item() of obs-scene-load-fields.c.h
 * call: the original statics of obs-scene-load.c.h, later in the same group
 * (#7148). The hybrid's are the Rust ones. */
static void scene_load(void *data, obs_data_t *settings);
static void scene_load_item(struct obs_scene *scene, obs_data_t *item_data);
void obs_scene_load(void *data, obs_data_t *settings);
void obs_scene_load_item(struct obs_scene *scene, obs_data_t *item_data);

void obs_scene_load(void *data, obs_data_t *settings)
{
	scene_load(data, settings);
}

void obs_scene_load_item(struct obs_scene *scene, obs_data_t *item_data)
{
	scene_load_item(scene, item_data);
}
