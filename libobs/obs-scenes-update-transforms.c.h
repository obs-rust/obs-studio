#include "libobs/build/libobs.pch.h"

/* update_transforms_and_prune_sources(), moved verbatim out of
 * obs-scene.c.h, kept for the C reference (group
 * libobs.ported-scenes-update-transforms), where
 * obs_scene_update_transforms_and_prune_sources() in
 * obs-scenes-update-transforms-entry.c.h calls it and gives it the release
 * list type and the two statics of obs-scene.c.h it names. The hybrid runs
 * the Rust port (obs-scene::update_transforms, #7178) over
 * obs-scenes-update-transforms-fields.c.h. It defines the scene lock macros
 * of obs-scene.c.h it uses (the same definitions) and drops them after.
 * item_needs_transform_update() and update_item_transform() are declared in
 * obs-scene-item-transform-update.h. */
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
