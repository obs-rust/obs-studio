#include "libobs/build/libobs.pch.h"

/* The fields of get_sceneitem_parent_group() (#7222), which the Rust
 * obs_sceneitem_parent_group_run() walks in the original's order; C keeps
 * the scene's and the items' layout (the list links, the group flag, the
 * parent and the group source's context data), so no layout is mirrored.
 * Hidden in libobs: not EXPORT.
 *
 * get_sceneitem_parent_group() stays static here for
 * obs_sceneitem_parent_group_lookup() of obs-scene.c.h, which declares it,
 * and for obs-scene-reorder-items2-fields.c.h. The C reference's
 * obs-sceneitem-parent-group-entry.c.h gives the original the same symbol. */
obs_sceneitem_t *obs_sceneitem_parent_group_run(obs_scene_t *scene, obs_sceneitem_t *group_subitem);

bool obs_sceneitem_parent_group_is_group(const obs_sceneitem_t *item);
obs_sceneitem_t *obs_sceneitem_parent_group_first(const obs_scene_t *scene);
obs_sceneitem_t *obs_sceneitem_parent_group_next(const obs_sceneitem_t *item);
void *obs_sceneitem_parent_group_sub_scene(const obs_sceneitem_t *group);
void *obs_sceneitem_parent_group_parent(const obs_sceneitem_t *item);

static inline obs_sceneitem_t *get_sceneitem_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	return obs_sceneitem_parent_group_run(scene, group_subitem);
}

bool obs_sceneitem_parent_group_is_group(const obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_sceneitem_t *obs_sceneitem_parent_group_first(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_sceneitem_parent_group_next(const obs_sceneitem_t *item)
{
	return item->next;
}

void *obs_sceneitem_parent_group_sub_scene(const obs_sceneitem_t *group)
{
	return group->source->context.data;
}

void *obs_sceneitem_parent_group_parent(const obs_sceneitem_t *item)
{
	return item->parent;
}
