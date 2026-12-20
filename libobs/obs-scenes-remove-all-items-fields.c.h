#include "libobs/build/libobs.pch.h"

/* The scene's fields, the locks and the calls of remove_all_items()
 * (#7184), which the Rust obs_scene_remove_all_items() runs in the
 * original's order; C keeps the scene's and items' layout, the full lock,
 * obs_sceneitem_remove_internal() and obs_sceneitem_release(), so no layout
 * is mirrored. Hidden in libobs: not EXPORT.
 *
 * remove_all_items() stays static here for scene_destroy() in
 * obs-scene.c.h, earlier in this group, which declares it, and for
 * obs-scene-load-fields.c.h. The C reference's
 * obs-scenes-remove-all-items-entry.c.h calls
 * obs_scene_remove_all_items_full_lock(),
 * obs_scene_remove_all_items_full_unlock() and
 * obs_scene_remove_all_items_remove_internal() for the three statics of
 * obs-scene.c.h the original names. */
void obs_scene_remove_all_items(obs_scene_t *scene);

void obs_scene_remove_all_items_full_lock(obs_scene_t *scene);
void obs_scene_remove_all_items_full_unlock(obs_scene_t *scene);
obs_sceneitem_t *obs_scene_remove_all_items_first_item(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_remove_all_items_next(const obs_sceneitem_t *item);
void obs_scene_remove_all_items_remove_internal(obs_sceneitem_t *item);
void obs_scene_remove_all_items_release(obs_sceneitem_t *item);

static inline void remove_all_items(struct obs_scene *scene)
{
	obs_scene_remove_all_items(scene);
}

void obs_scene_remove_all_items_full_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_remove_all_items_full_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

obs_sceneitem_t *obs_scene_remove_all_items_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_remove_all_items_next(const obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_remove_all_items_remove_internal(obs_sceneitem_t *item)
{
	obs_sceneitem_remove_internal(item);
}

/* After the full unlock, in list order. */
void obs_scene_remove_all_items_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}
