#include "libobs/build/libobs.pch.h"

/* The fields and the tree walk of move_would_recurse() (#7231), which the
 * Rust obs_scene_would_recurse_run() decides over; C keeps the item's and
 * scene's source fields and the obs_source_enum_full_tree() call, so no
 * layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * move_would_recurse() stays static here for
 * obs_scene_reorder_items2_would_recurse() of
 * obs-scene-reorder-items2-fields.c.h and
 * obs_sceneitem_group_add_remove_would_recurse() of
 * obs-sceneitem-group-add-remove-fields.c.h, which declare it. The C
 * reference's obs-scenes-would-recurse-entry.c.h gives the original the same
 * symbol. */
bool obs_scene_would_recurse_run(obs_scene_t *to, obs_sceneitem_t *item);

obs_source_t *obs_scene_would_recurse_item_source(const obs_sceneitem_t *item);
obs_source_t *obs_scene_would_recurse_scene_source(const obs_scene_t *scene);
void obs_scene_would_recurse_enum_full_tree(obs_source_t *root, obs_source_enum_proc_t callback, void *param);

static inline bool move_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	return obs_scene_would_recurse_run(to, item);
}

obs_source_t *obs_scene_would_recurse_item_source(const obs_sceneitem_t *item)
{
	return item->source;
}

obs_source_t *obs_scene_would_recurse_scene_source(const obs_scene_t *scene)
{
	return scene->source;
}

void obs_scene_would_recurse_enum_full_tree(obs_source_t *root, obs_source_enum_proc_t callback, void *param)
{
	obs_source_enum_full_tree(root, callback, param);
}
