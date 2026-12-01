#include "libobs/build/libobs.pch.h"

/* The item and scene fields and the calls of obs_sceneitem_group_ungroup()
 * and obs_sceneitem_group_ungroup2(). The Rust core runs them in the
 * original's order; C keeps the items' and scenes' layout and the static
 * full_lock(), full_unlock(), signal_item_remove(), remove_group_transform(),
 * obs_scene_add_internal(), duplicate_item_data(), apply_group_transform(),
 * detach_sceneitem() and signal_refresh() of obs-scene.c.h (earlier in this
 * unity group; the scene's other paths call them too), and the release. The
 * original in the reference-only group reaches the static ones through the
 * calls below, which keep their signatures. */
bool obs_sceneitem_group_ungroup_is_group(obs_sceneitem_t *item);
obs_scene_t *obs_sceneitem_group_ungroup_parent(obs_sceneitem_t *item);
obs_scene_t *obs_sceneitem_group_ungroup_subscene(obs_sceneitem_t *item);
obs_sceneitem_t *obs_sceneitem_group_ungroup_first(obs_scene_t *scene);
obs_sceneitem_t *obs_sceneitem_group_ungroup_next(obs_sceneitem_t *item);
obs_source_t *obs_sceneitem_group_ungroup_source(obs_sceneitem_t *item);
void obs_sceneitem_group_ungroup_signal_remove(obs_scene_t *scene, obs_sceneitem_t *item);
void obs_sceneitem_group_ungroup_lock(obs_scene_t *scene);
void obs_sceneitem_group_ungroup_unlock(obs_scene_t *scene);
void obs_sceneitem_group_ungroup_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
obs_sceneitem_t *obs_sceneitem_group_ungroup_add(obs_scene_t *scene, obs_source_t *source,
						 obs_sceneitem_t *insert_after, int64_t id);
void obs_sceneitem_group_ungroup_copy(obs_sceneitem_t *dst, obs_sceneitem_t *src, bool defer_texture_update,
				      bool duplicate_hotkeys);
void obs_sceneitem_group_ungroup_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_sceneitem_group_ungroup_detach(obs_sceneitem_t *item);
void obs_sceneitem_group_ungroup_release(obs_sceneitem_t *item);
void obs_sceneitem_group_ungroup_refresh(obs_scene_t *scene);

bool obs_sceneitem_group_ungroup_is_group(obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_sceneitem_group_ungroup_parent(obs_sceneitem_t *item)
{
	return item->parent;
}

obs_scene_t *obs_sceneitem_group_ungroup_subscene(obs_sceneitem_t *item)
{
	return item->source->context.data;
}

obs_sceneitem_t *obs_sceneitem_group_ungroup_first(obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_sceneitem_group_ungroup_next(obs_sceneitem_t *item)
{
	return item->next;
}

obs_source_t *obs_sceneitem_group_ungroup_source(obs_sceneitem_t *item)
{
	return item->source;
}

void obs_sceneitem_group_ungroup_signal_remove(obs_scene_t *scene, obs_sceneitem_t *item)
{
	signal_item_remove(scene, item);
}

void obs_sceneitem_group_ungroup_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_sceneitem_group_ungroup_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}

void obs_sceneitem_group_ungroup_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	remove_group_transform(group, item);
}

obs_sceneitem_t *obs_sceneitem_group_ungroup_add(obs_scene_t *scene, obs_source_t *source,
						 obs_sceneitem_t *insert_after, int64_t id)
{
	return obs_scene_add_internal(scene, source, insert_after, id);
}

void obs_sceneitem_group_ungroup_copy(obs_sceneitem_t *dst, obs_sceneitem_t *src, bool defer_texture_update,
				      bool duplicate_hotkeys)
{
	duplicate_item_data(dst, src, defer_texture_update, duplicate_hotkeys);
}

void obs_sceneitem_group_ungroup_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	apply_group_transform(item, group);
}

void obs_sceneitem_group_ungroup_detach(obs_sceneitem_t *item)
{
	detach_sceneitem(item);
}

void obs_sceneitem_group_ungroup_release(obs_sceneitem_t *item)
{
	obs_sceneitem_release(item);
}

void obs_sceneitem_group_ungroup_refresh(obs_scene_t *scene)
{
	signal_refresh(scene);
}
