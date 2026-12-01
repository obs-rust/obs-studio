#include "libobs/build/libobs.pch.h"

/* obs_scene_add_group(), obs_scene_add_group2() and obs_scene_insert_group2(),
 * moved verbatim from obs-scene.c.h (#6049); the C reference compiles them in
 * their own group. obs_scene_insert_group() is declared in obs.h;
 * signal_refresh() is static in obs-scene.c.h, in libobs.core-source, which
 * obs-scene-add-group-fields.c.h hands over. */
void obs_scene_add_group_refresh(obs_scene_t *scene);

#define signal_refresh obs_scene_add_group_refresh

obs_sceneitem_t *obs_scene_add_group(obs_scene_t *scene, const char *name)
{
	return obs_scene_insert_group(scene, name, NULL, 0);
}

obs_sceneitem_t *obs_scene_add_group2(obs_scene_t *scene, const char *name, bool signal)
{
	return obs_scene_insert_group2(scene, name, NULL, 0, signal);
}

obs_sceneitem_t *obs_scene_insert_group2(obs_scene_t *scene, const char *name, obs_sceneitem_t **items, size_t count,
					 bool signal)
{
	obs_sceneitem_t *item = obs_scene_insert_group(scene, name, items, count);
	if (signal && item)
		signal_refresh(scene);
	return item;
}

#undef signal_refresh
