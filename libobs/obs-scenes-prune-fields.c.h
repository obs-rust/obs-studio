#include "libobs/build/libobs.pch.h"

/* The C steps of Rust obs_scene_prune_sources() (#5731): the scene's video
 * lock, the static update walk of obs-scene.c.h in this unity group (group
 * recursion, transform updates, item_remove signals) and the release of each
 * item it removed. The C reference's obs-scenes-prune-support.c.h forwards
 * the original's walk to obs_scene_prune_update_transforms() here, so both
 * run the same walk. */
static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed);

typedef void (*obs_scene_prune_removed_t)(void *param, obs_sceneitem_t *item);
void obs_scene_prune_video_lock(obs_scene_t *scene);
void obs_scene_prune_video_unlock(obs_scene_t *scene);
void obs_scene_prune_update_transforms(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
				       obs_sceneitem_t *group_sceneitem, bool scene_size_changed);
void obs_scene_prune_walk(obs_scene_t *scene, obs_scene_prune_removed_t removed, void *param);
void obs_scene_prune_release(obs_sceneitem_t *item);

void obs_scene_prune_video_lock(obs_scene_t *scene)
{
	pthread_mutex_lock(&scene->video_mutex);
}

void obs_scene_prune_video_unlock(obs_scene_t *scene)
{
	pthread_mutex_unlock(&scene->video_mutex);
}

void obs_scene_prune_update_transforms(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
				       obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	update_transforms_and_prune_sources(scene, remove_items, group_sceneitem, scene_size_changed);
}

/* The walk from the top of the scene, as the original runs it; each removed
 * item, in the order the walk collected it, goes to removed(). */
void obs_scene_prune_walk(obs_scene_t *scene, obs_scene_prune_removed_t removed, void *param)
{
	obs_scene_item_ptr_array_t remove_items;
	da_init(remove_items);

	update_transforms_and_prune_sources(scene, &remove_items, NULL, false);
	for (size_t i = 0; i < remove_items.num; i++)
		removed(param, remove_items.array[i]);

	da_free(remove_items);
}

void obs_scene_prune_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}
