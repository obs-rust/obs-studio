#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_group_ungroup() and obs_sceneitem_group_ungroup2(), moved
 * verbatim from obs-scene.c.h (#6053); the C reference compiles them in their
 * own group. full_lock(), full_unlock(), signal_item_remove(),
 * remove_group_transform(), obs_scene_add_internal(), duplicate_item_data(),
 * apply_group_transform(), detach_sceneitem() and signal_refresh() are static
 * in obs-scene.c.h, in libobs.core-source, which
 * obs-sceneitem-group-ungroup-fields.c.h hands over. */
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
void obs_sceneitem_group_ungroup_refresh(obs_scene_t *scene);

#define signal_item_remove obs_sceneitem_group_ungroup_signal_remove
#define full_lock obs_sceneitem_group_ungroup_lock
#define full_unlock obs_sceneitem_group_ungroup_unlock
#define remove_group_transform obs_sceneitem_group_ungroup_remove_transform
#define obs_scene_add_internal obs_sceneitem_group_ungroup_add
#define duplicate_item_data obs_sceneitem_group_ungroup_copy
#define apply_group_transform obs_sceneitem_group_ungroup_apply_transform
#define detach_sceneitem obs_sceneitem_group_ungroup_detach
#define signal_refresh obs_sceneitem_group_ungroup_refresh

void obs_sceneitem_group_ungroup(obs_sceneitem_t *item)
{
	if (!item || !item->is_group)
		return;

	obs_scene_t *scene = item->parent;
	obs_scene_t *subscene = item->source->context.data;
	obs_sceneitem_t *insert_after = item;
	obs_sceneitem_t *first;
	obs_sceneitem_t *last;

	signal_item_remove(scene, item);

	full_lock(scene);

	/* ------------------------- */

	full_lock(subscene);
	first = subscene->first_item;
	last = first;
	while (last) {
		obs_sceneitem_t *dst;

		remove_group_transform(item, last);
		dst = obs_scene_add_internal(scene, last->source, insert_after, 0);
		duplicate_item_data(dst, last, true, true);
		apply_group_transform(last, item);

		if (!last->next)
			break;

		insert_after = dst;
		last = last->next;
	}
	full_unlock(subscene);

	/* ------------------------- */

	detach_sceneitem(item);
	full_unlock(scene);

	obs_sceneitem_release(item);
}

void obs_sceneitem_group_ungroup2(obs_sceneitem_t *item, bool signal)
{
	if (!obs_scene_item_order_item_attached(item != NULL, item && item->parent))
		return;

	obs_scene_t *scene = item->parent;
	obs_sceneitem_group_ungroup(item);
	if (signal)
		signal_refresh(scene);
}

#undef signal_refresh
#undef detach_sceneitem
#undef apply_group_transform
#undef duplicate_item_data
#undef obs_scene_add_internal
#undef remove_group_transform
#undef full_unlock
#undef full_lock
#undef signal_item_remove
