#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_group_add_item() and obs_sceneitem_group_remove_item(), moved
 * verbatim from obs-scene.c.h (#6055); the C reference compiles them in their
 * own group. full_lock(), full_unlock(), move_would_recurse(),
 * remove_group_transform(), detach_sceneitem(), attach_sceneitem(),
 * move_active_child(), apply_group_transform(), resize_group() and
 * signal_refresh() are static in obs-scene.c.h, in libobs.core-source, which
 * obs-sceneitem-group-add-remove-fields.c.h hands over. */
void obs_sceneitem_group_add_remove_lock(obs_scene_t *scene);
void obs_sceneitem_group_add_remove_unlock(obs_scene_t *scene);
bool obs_sceneitem_group_add_remove_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_detach(obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_attach(obs_scene_t *parent, obs_sceneitem_t *item, obs_sceneitem_t *prev);
void obs_sceneitem_group_add_remove_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_sceneitem_group_add_remove_resize(obs_sceneitem_t *group, bool scene_resize);
void obs_sceneitem_group_add_remove_refresh(obs_scene_t *scene);

#define full_lock obs_sceneitem_group_add_remove_lock
#define full_unlock obs_sceneitem_group_add_remove_unlock
#define move_would_recurse obs_sceneitem_group_add_remove_would_recurse
#define remove_group_transform obs_sceneitem_group_add_remove_remove_transform
#define detach_sceneitem obs_sceneitem_group_add_remove_detach
#define attach_sceneitem obs_sceneitem_group_add_remove_attach
#define move_active_child obs_sceneitem_group_add_remove_move_active_child
#define apply_group_transform obs_sceneitem_group_add_remove_apply_transform
#define resize_group obs_sceneitem_group_add_remove_resize
#define signal_refresh obs_sceneitem_group_add_remove_refresh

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

#undef signal_refresh
#undef resize_group
#undef apply_group_transform
#undef move_active_child
#undef attach_sceneitem
#undef detach_sceneitem
#undef remove_group_transform
#undef move_would_recurse
#undef full_unlock
#undef full_lock
