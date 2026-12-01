#include "libobs/build/libobs.pch.h"

/* The item fields, scene locks and calls of obs_sceneitem_remove(). The Rust
 * core runs them in the original's order; C keeps the item's layout, the
 * parent asserts, the static full_lock(), full_unlock() and
 * obs_sceneitem_remove_internal() of obs-scene.c.h (earlier in this unity
 * group) and the release. The original in the reference-only group reaches
 * the static ones through obs_sceneitem_remove_lock(),
 * obs_sceneitem_remove_unlock() and obs_sceneitem_remove_detach(). */
bool obs_sceneitem_remove_removed(obs_sceneitem_t *item);
obs_scene_t *obs_sceneitem_remove_parent(obs_sceneitem_t *item);
void obs_sceneitem_remove_lock(obs_scene_t *scene);
void obs_sceneitem_remove_detach(obs_sceneitem_t *item);
void obs_sceneitem_remove_unlock(obs_scene_t *scene);
void obs_sceneitem_remove_release(obs_sceneitem_t *item);

bool obs_sceneitem_remove_removed(obs_sceneitem_t *item)
{
	return item->removed;
}

obs_scene_t *obs_sceneitem_remove_parent(obs_sceneitem_t *item)
{
	obs_scene_t *scene = item->parent;

	assert(scene != NULL);
	assert(scene->source != NULL);

	return scene;
}

void obs_sceneitem_remove_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_sceneitem_remove_detach(obs_sceneitem_t *item)
{
	obs_sceneitem_remove_internal(item);
}

void obs_sceneitem_remove_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

void obs_sceneitem_remove_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}
