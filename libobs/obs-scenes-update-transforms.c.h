#include "libobs/build/libobs.pch.h"

/* update_transforms_and_prune_sources(): the per-frame walk that
 * scene_video_render() runs under a top-level scene's video lock (#7178),
 * moved verbatim from obs-scene.c.h. It sorts after obs-scene.c.h in the
 * core-source unity group, which declares it, so the file-local
 * obs_scene_item_ptr_array_t, obs_sceneitem_remove_internal() and
 * resize_group() are in scope; it defines the scene lock macros it uses
 * (the same definitions as obs-scene.c.h, which drops them at its end) and
 * drops them after. item_needs_transform_update() and
 * update_item_transform() are declared in obs-scene-item-transform-update.h. */
#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

/* assumes video lock */
static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	struct obs_scene_item *item = scene->first_item;
	bool rebuild_group = group_sceneitem && os_atomic_load_bool(&group_sceneitem->update_group_resize);

	while (item) {
		if (obs_source_removed(item->source)) {
			struct obs_scene_item *del_item = item;
			item = item->next;

			obs_sceneitem_remove_internal(del_item);
			da_push_back(*remove_items, &del_item);
			rebuild_group = true;
			continue;
		}

		if (item->is_group) {
			obs_scene_t *group_scene = item->source->context.data;

			video_lock(group_scene);
			update_transforms_and_prune_sources(group_scene, remove_items, item, scene_size_changed);
			video_unlock(group_scene);
		}

		if (item_needs_transform_update(item, scene_size_changed)) {
			update_item_transform(item, true);
			rebuild_group = true;
		}

		item = item->next;
	}

	if (rebuild_group && group_sceneitem)
		resize_group(group_sceneitem, scene_size_changed);
}

#undef video_unlock
#undef video_lock
