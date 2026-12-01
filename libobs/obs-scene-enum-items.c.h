#include "libobs/build/libobs.pch.h"

/* obs_scene_enum_items() and its scene_has_item(), moved verbatim from
 * obs-scene.c.h (#6066); the C reference compiles them in their own group.
 * full_lock() and full_unlock() are static in obs-scene.c.h, in
 * libobs.core-source, which hands them over as obs_scene_atomic_full_lock()
 * and obs_scene_atomic_full_unlock(). obs_scene_item_ptr_array_t is a typedef
 * of obs-scene.c.h too, spelled out here. */
void obs_scene_atomic_full_lock(obs_scene_t *scene);
void obs_scene_atomic_full_unlock(obs_scene_t *scene);

#define full_lock obs_scene_atomic_full_lock
#define full_unlock obs_scene_atomic_full_unlock
#define obs_scene_item_ptr_array_t DARRAY(struct obs_scene_item *)

/* Must be called with the scene locked. Only compares pointers and follows the
 * links of items that are in the scene, which the scene lock protects. An item
 * that left the scene may be changed by whoever holds its new scene's lock, so
 * its fields must not be read here. */
static bool scene_has_item(const struct obs_scene *scene, const struct obs_scene_item *item)
{
	for (const struct obs_scene_item *cur = scene->first_item; cur; cur = cur->next) {
		if (cur == item)
			return true;
	}
	return false;
}

void obs_scene_enum_items(obs_scene_t *scene, bool (*callback)(obs_scene_t *, obs_sceneitem_t *, void *), void *param)
{
	struct obs_scene_item *item;
	obs_scene_item_ptr_array_t items;

	if (!scene || !callback)
		return;

	da_init(items);

	full_lock(scene);

	/* The callback may remove items other than the current one, or move them
	 * to another scene (a group), so walk a snapshot that holds a reference
	 * to every item and skip the ones that are no longer in this scene.
	 * Membership is decided by the scene's own item list, which the scene
	 * lock we hold protects; the fields of an item that has left the scene
	 * are not read. An item being removed stays in the list until it is
	 * detached, but it is already marked removed (also while its removal
	 * signals run), and its removal needs this scene's lock. */
	item = scene->first_item;
	while (item) {
		obs_sceneitem_addref(item);
		da_push_back(items, &item);
		item = item->next;
	}

	for (size_t i = 0; i < items.num; i++) {
		item = items.array[i];

		if (!scene_has_item(scene, item) || item->removed)
			continue;

		if (!callback(scene, item, param))
			break;
	}

	for (size_t i = 0; i < items.num; i++)
		obs_sceneitem_release(items.array[i]);

	da_free(items);

	full_unlock(scene);
}

#undef obs_scene_item_ptr_array_t
#undef full_unlock
#undef full_lock
