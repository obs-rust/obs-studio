#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_save(), sceneitem_restore() and obs_sceneitems_add(), moved
 * verbatim from obs-scene.c.h (#6045); the C reference compiles them in
 * their own group. scene_save_item() and scene_load_item() are static in
 * obs-scene.c.h, in libobs.core-source, which
 * obs-sceneitem-save-add-fields.c.h hands over. */
void obs_sceneitem_save_item(obs_data_array_t *array, struct obs_scene_item *item, struct obs_scene_item *backup_group);
void obs_sceneitems_add_load(struct obs_scene *scene, obs_data_t *item_data);

#define scene_save_item obs_sceneitem_save_item
#define scene_load_item obs_sceneitems_add_load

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

#undef scene_load_item
#undef scene_save_item
