#include "libobs/build/libobs.pch.h"

/* The scene and item steps of obs_scene_enum_items(). The Rust core runs them
 * in the original's order; C keeps the scene's full lock (the static
 * full_lock() and full_unlock() of obs-scene.c.h, later in this unity group),
 * the item links, the removed flag and the item references, so no layout is
 * mirrored. The original in the reference-only group locks through
 * obs_scene_atomic_full_lock() and obs_scene_atomic_full_unlock(), which call
 * the same two. */
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);

void obs_scene_enum_items_lock(obs_scene_t *scene);
void obs_scene_enum_items_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_items_first(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_enum_items_next(obs_sceneitem_t *item);
void obs_scene_enum_items_addref(obs_sceneitem_t *item);
void obs_scene_enum_items_release(obs_sceneitem_t *item);
bool obs_scene_enum_items_removed(obs_sceneitem_t *item);
int64_t obs_scene_enum_items_generation(obs_scene_t *scene);

void obs_scene_enum_items_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_enum_items_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_enum_items_first(obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_enum_items_next(obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_enum_items_addref(obs_sceneitem_t *item)
{
	obs_sceneitem_addref(item);
}

void obs_scene_enum_items_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

bool obs_scene_enum_items_removed(obs_sceneitem_t *item)
{
	return item->removed;
}

int64_t obs_scene_enum_items_generation(obs_scene_t *scene)
{
	return os_atomic_load_long(&scene->list_generation);
}
