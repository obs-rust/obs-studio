#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_group_ungroup() and obs_sceneitem_group_ungroup2(), moved
 * verbatim from obs-scene.c.h (#6053). They come after obs-scene.c.h in
 * libobs.core-source, which defines the static full_lock(), full_unlock(),
 * signal_item_remove(), remove_group_transform(), obs_scene_add_internal(),
 * duplicate_item_data(), apply_group_transform(), detach_sceneitem() and
 * signal_refresh() they call. */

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
