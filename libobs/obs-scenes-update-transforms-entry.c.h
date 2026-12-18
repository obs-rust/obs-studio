#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_update_transforms_and_prune_sources(), which
 * the static update_transforms_and_prune_sources() of
 * obs-scenes-update-transforms-fields.c.h calls: the original static of
 * obs-scenes-update-transforms.c.h, later in this group (#7178). The hybrid's
 * is the Rust one.
 *
 * The original names the file-local release list type and two statics of
 * obs-scene.c.h, which is in another group: this group repeats the type and
 * forwards the two to the live adapter, which calls them, so the original
 * runs the same code as before. */
typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

void obs_scene_update_transforms_and_prune_sources(obs_scene_t *scene, void *remove_items,
						   obs_sceneitem_t *group_sceneitem, bool scene_size_changed);
void obs_scene_update_transforms_remove_internal(obs_sceneitem_t *item);
void obs_scene_update_transforms_resize_group(obs_sceneitem_t *group, bool scene_size_changed);

static inline void obs_sceneitem_remove_internal(obs_sceneitem_t *item)
{
	obs_scene_update_transforms_remove_internal(item);
}

static inline void resize_group(obs_sceneitem_t *group, bool scene_resize)
{
	obs_scene_update_transforms_resize_group(group, scene_resize);
}

static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed);

void obs_scene_update_transforms_and_prune_sources(obs_scene_t *scene, void *remove_items,
						   obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	update_transforms_and_prune_sources(scene, remove_items, group_sceneitem, scene_size_changed);
}
