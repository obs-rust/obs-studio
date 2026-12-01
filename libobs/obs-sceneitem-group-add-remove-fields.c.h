#include "libobs/build/libobs.pch.h"

/* The item and scene fields and the calls of obs_sceneitem_group_add_item()
 * and obs_sceneitem_group_remove_item(). The Rust core runs them in the
 * original's order; C keeps the items' and scenes' layout, the static
 * full_lock(), full_unlock(), move_would_recurse(), remove_group_transform(),
 * detach_sceneitem(), attach_sceneitem(), move_active_child(),
 * apply_group_transform(), resize_group() and signal_refresh() of
 * obs-scene.c.h (earlier in this unity group; the scene's other paths call
 * them too), and the recursion warning. The original in the reference-only
 * group reaches the static ones through the calls below, which keep their
 * signatures. */
bool obs_sceneitem_group_add_remove_is_group(obs_sceneitem_t *item);
obs_scene_t *obs_sceneitem_group_add_remove_parent(obs_sceneitem_t *item);
obs_scene_t *obs_sceneitem_group_add_remove_group_scene(obs_sceneitem_t *group);
bool obs_sceneitem_group_add_remove_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_warn_recurse(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_sceneitem_group_add_remove_lock(obs_scene_t *scene);
void obs_sceneitem_group_add_remove_unlock(obs_scene_t *scene);
void obs_sceneitem_group_add_remove_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_detach(obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_attach(obs_scene_t *parent, obs_sceneitem_t *item, obs_sceneitem_t *prev);
void obs_sceneitem_group_add_remove_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_sceneitem_group_add_remove_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_sceneitem_group_add_remove_resize(obs_sceneitem_t *group, bool scene_resize);
void obs_sceneitem_group_add_remove_refresh(obs_scene_t *scene);

bool obs_sceneitem_group_add_remove_is_group(obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_sceneitem_group_add_remove_parent(obs_sceneitem_t *item)
{
	return item->parent;
}

obs_scene_t *obs_sceneitem_group_add_remove_group_scene(obs_sceneitem_t *group)
{
	return group->source->context.data;
}

bool obs_sceneitem_group_add_remove_would_recurse(obs_scene_t *to, obs_sceneitem_t *item)
{
	return move_would_recurse(to, item);
}

/* The original's warning, word for word. */
void obs_sceneitem_group_add_remove_warn_recurse(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	blog(LOG_WARNING, "Not adding '%s' to group '%s': it contains the group", obs_source_get_name(item->source),
	     obs_source_get_name(group->source));
}

void obs_sceneitem_group_add_remove_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_sceneitem_group_add_remove_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

void obs_sceneitem_group_add_remove_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	remove_group_transform(group, item);
}

void obs_sceneitem_group_add_remove_detach(obs_sceneitem_t *item)
{
	detach_sceneitem(item);
}

void obs_sceneitem_group_add_remove_attach(obs_scene_t *parent, obs_sceneitem_t *item, obs_sceneitem_t *prev)
{
	attach_sceneitem(parent, item, prev);
}

void obs_sceneitem_group_add_remove_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	move_active_child(from, to, item);
}

void obs_sceneitem_group_add_remove_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	apply_group_transform(item, group);
}

void obs_sceneitem_group_add_remove_resize(obs_sceneitem_t *group, bool scene_resize)
{
	resize_group(group, scene_resize);
}

void obs_sceneitem_group_add_remove_refresh(obs_scene_t *scene)
{
	signal_refresh(scene);
}
