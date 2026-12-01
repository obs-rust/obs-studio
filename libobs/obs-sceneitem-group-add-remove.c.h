#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_group_add_item() and obs_sceneitem_group_remove_item(), moved
 * verbatim from obs-scene.c.h (#6055). They come after obs-scene.c.h in
 * libobs.core-source, which defines the static full_lock(), full_unlock(),
 * move_would_recurse(), remove_group_transform(), detach_sceneitem(),
 * attach_sceneitem(), move_active_child(), apply_group_transform(),
 * resize_group() and signal_refresh() they call. */

void obs_sceneitem_group_add_item(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	if (!group || !group->is_group || !item)
		return;

	obs_scene_t *scene = group->parent;
	obs_scene_t *groupscene = group->source->context.data;

	if (!obs_scene_item_order_add_item_allowed(item->parent, scene, groupscene))
		return;

	if (move_would_recurse(groupscene, item)) {
		blog(LOG_WARNING, "Not adding '%s' to group '%s': it contains the group",
		     obs_source_get_name(item->source), obs_source_get_name(group->source));
		return;
	}

	/* ------------------------- */

	full_lock(scene);
	full_lock(groupscene);

	remove_group_transform(group, item);

	detach_sceneitem(item);
	attach_sceneitem(groupscene, item, NULL);
	move_active_child(scene, groupscene, item);

	apply_group_transform(item, group);

	resize_group(group, false);

	full_unlock(groupscene);
	full_unlock(scene);

	/* ------------------------- */

	signal_refresh(scene);
}

void obs_sceneitem_group_remove_item(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	if (!item || !group || !group->is_group)
		return;

	obs_scene_t *groupscene = item->parent;
	obs_scene_t *scene = group->parent;

	if (!obs_scene_item_order_remove_item_allowed(item->parent == group->source->context.data))
		return;

	/* ------------------------- */

	full_lock(scene);
	full_lock(groupscene);

	remove_group_transform(group, item);

	detach_sceneitem(item);
	attach_sceneitem(scene, item, NULL);
	move_active_child(groupscene, scene, item);

	resize_group(group, false);

	full_unlock(groupscene);
	full_unlock(scene);

	/* ------------------------- */

	signal_refresh(scene);
}
