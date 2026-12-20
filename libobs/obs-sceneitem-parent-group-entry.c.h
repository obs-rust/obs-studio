#include "libobs/build/libobs.pch.h"

/* The C reference's obs_sceneitem_parent_group_run(), which the static
 * get_sceneitem_parent_group() of obs-sceneitem-parent-group-fields.c.h
 * calls: the original static of obs-sceneitem-parent-group.c.h, later in this
 * group (#7222). The hybrid's is the Rust one. */
obs_sceneitem_t *obs_sceneitem_parent_group_run(obs_scene_t *scene, obs_sceneitem_t *group_subitem);

static obs_sceneitem_t *get_sceneitem_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem);

obs_sceneitem_t *obs_sceneitem_parent_group_run(obs_scene_t *scene, obs_sceneitem_t *group_subitem)
{
	return get_sceneitem_parent_group(scene, group_subitem);
}
