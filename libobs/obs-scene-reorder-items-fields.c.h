#include "libobs/build/libobs.pch.h"

/* The scene and item fields and the calls of obs_scene_reorder_items() (#5703).
 * The Rust core runs them in the original's order; C keeps the items' and the
 * scene's layout (the list links included), the static full_lock(),
 * full_unlock() and signal_reorder() of obs-scene.c.h (later in this unity
 * group) and the scene references. The original in the reference-only group
 * reaches the static ones through the calls below
 * (obs-scene-reorder-items-support.c.h). */
static inline void full_lock(struct obs_scene *scene);
static inline void full_unlock(struct obs_scene *scene);
static inline void signal_reorder(struct obs_scene_item *item);

obs_scene_t *obs_scene_reorder_items_get_ref(obs_scene_t *scene);
void obs_scene_reorder_items_release(obs_scene_t *scene);
void obs_scene_reorder_items_lock(obs_scene_t *scene);
void obs_scene_reorder_items_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_reorder_items_first(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_reorder_items_next(obs_sceneitem_t *item);
void obs_scene_reorder_items_set_first(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_scene_reorder_items_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev);
void obs_scene_reorder_items_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next);
void obs_scene_reorder_items_signal(struct obs_scene_item *item);

obs_scene_t *obs_scene_reorder_items_get_ref(obs_scene_t *scene)
{
	return obs_scene_get_ref(scene);
}

void obs_scene_reorder_items_release(obs_scene_t *scene)
{
	obs_scene_release(scene);
}

void obs_scene_reorder_items_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_reorder_items_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_reorder_items_first(obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_reorder_items_next(obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_reorder_items_set_first(obs_scene_t *scene, obs_sceneitem_t *item)
{
	scene->first_item = item;
}

void obs_scene_reorder_items_set_prev(obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	item->prev = prev;
}

void obs_scene_reorder_items_set_next(obs_sceneitem_t *item, obs_sceneitem_t *next)
{
	item->next = next;
}

void obs_scene_reorder_items_signal(struct obs_scene_item *item)
{
	signal_reorder(item);
}
