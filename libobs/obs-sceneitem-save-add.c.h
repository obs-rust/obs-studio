#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_save(), sceneitem_restore() and obs_sceneitems_add(), moved
 * verbatim from obs-scene.c.h (#6045). They follow obs-scene.c.h in
 * libobs.core-source, whose static scene_save_item() and scene_load_item()
 * (also called by scene_save() and scene_load()) they call. */
void obs_sceneitem_save(obs_sceneitem_t *item, obs_data_array_t *arr)
{
	scene_save_item(arr, item, NULL);
}

void sceneitem_restore(obs_data_t *data, void *vp);
void sceneitem_restore(obs_data_t *data, void *vp)
{
	obs_scene_t *scene = (obs_scene_t *)vp;
	scene_load_item(scene, data);
}

void obs_sceneitems_add(obs_scene_t *scene, obs_data_array_t *data)
{
	obs_data_array_enum(data, sceneitem_restore, scene);
}
