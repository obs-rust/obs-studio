#include "libobs/build/libobs.pch.h"

/* The steps of obs_scene_add_group(), obs_scene_add_group2() and
 * obs_scene_insert_group2(). The Rust core runs them in the original's order;
 * C keeps obs_scene_insert_group() (declared in obs.h) and signal_refresh(),
 * static in obs-scene.c.h (later in this unity group;
 * obs_sceneitem_group_ungroup2(), obs_sceneitem_group_add_item() and
 * obs_sceneitem_group_remove_item() call it too), so no layout is mirrored.
 * The original in the reference-only group reaches signal_refresh() through
 * obs_scene_add_group_refresh(). */
static inline void signal_refresh(obs_scene_t *scene);

obs_sceneitem_t *obs_scene_add_group_insert(obs_scene_t *scene, const char *name, obs_sceneitem_t **items,
					    size_t count);
void obs_scene_add_group_refresh(obs_scene_t *scene);

obs_sceneitem_t *obs_scene_add_group_insert(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count)
{
	return obs_scene_insert_group(scene, name, items, count);
}

void obs_scene_add_group_refresh(obs_scene_t *scene)
{
	signal_refresh(scene);
}
