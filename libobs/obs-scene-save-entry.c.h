#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_save() and obs_scene_save_item(), which the
 * static scene_save() and scene_save_item() of obs-scene-save-fields.c.h
 * call: the original statics of obs-scene-save.c.h, later in the same group
 * (#7117). The hybrid's are the Rust ones. */
static void scene_save(void *data, obs_data_t *settings);
static void scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);
void obs_scene_save(void *data, obs_data_t *settings);
void obs_scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);

void obs_scene_save(void *data, obs_data_t *settings)
{
	scene_save(data, settings);
}

void obs_scene_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	scene_save_item(array, item, backup_group);
}
