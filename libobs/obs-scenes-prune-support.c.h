#include "libobs/build/libobs.pch.h"

/* The unity-local walk of obs-scene.c.h that the original
 * obs_scene_prune_sources() calls, for the C reference's isolated group
 * libobs.ported-scenes-prune (#5731). It forwards to the live adapter
 * obs-scenes-prune-fields.c.h in libobs.core-source, which calls the walk
 * itself, so the original runs the same code as before. The array typedef is
 * file-local to obs-scene.c.h, so this group repeats it. */
typedef DARRAY(struct obs_scene_item *) obs_scene_item_ptr_array_t;

void obs_scene_prune_update_transforms(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
				       obs_sceneitem_t *group_sceneitem, bool scene_size_changed);

static void update_transforms_and_prune_sources(obs_scene_t *scene, obs_scene_item_ptr_array_t *remove_items,
						obs_sceneitem_t *group_sceneitem, bool scene_size_changed)
{
	obs_scene_prune_update_transforms(scene, remove_items, group_sceneitem, scene_size_changed);
}
