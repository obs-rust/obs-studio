#include "libobs/build/libobs.pch.h"

/* The steps of obs_sceneitem_save(), sceneitem_restore() and
 * obs_sceneitems_add(). The Rust core runs them in the original's order; C
 * keeps scene_save_item() and scene_load_item(), static in obs-scene.c.h
 * (earlier in this unity group; scene_save() and scene_load() call them
 * too), and obs_data_array_enum(), so no layout is mirrored. The original in
 * the reference-only group reaches the static ones through
 * obs_sceneitem_save_item() and obs_sceneitems_add_load(). */
void obs_sceneitem_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);
void obs_sceneitems_add_load(struct obs_scene *scene, obs_data_t *item_data);
void obs_sceneitems_add_enum(obs_data_array_t *array, void (*cb)(obs_data_t *data, void *param), void *param);

void obs_sceneitem_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group)
{
	scene_save_item(array, item, backup_group);
}

void obs_sceneitems_add_load(struct obs_scene *scene, obs_data_t *item_data)
{
	scene_load_item(scene, item_data);
}

void obs_sceneitems_add_enum(obs_data_array_t *array, void (*cb)(obs_data_t *data, void *param), void *param)
{
	obs_data_array_enum(array, cb, param);
}
