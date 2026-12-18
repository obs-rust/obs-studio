#include "libobs/build/libobs.pch.h"

/* remove_all_items(), moved verbatim out of obs-scene.c.h, kept for the C
 * reference (group libobs.ported-scenes-remove-all-items), where
 * obs_scene_remove_all_items() in obs-scenes-remove-all-items-entry.c.h
 * calls it and gives it the item list type and the three statics of
 * obs-scene.c.h it names. The hybrid runs the Rust port
 * (obs-scene::remove_all_items, #7184) over
 * obs-scenes-remove-all-items-fields.c.h. */
static void remove_all_items(struct obs_scene *scene)
{
	struct obs_scene_item *item;
	obs_scene_item_ptr_array_t items;

	da_init(items);

	full_lock(scene);

	item = scene->first_item;

	while (item) {
		struct obs_scene_item *del_item = item;
		item = item->next;

		obs_sceneitem_remove_internal(del_item);
		da_push_back(items, &del_item);
	}

	full_unlock(scene);

	for (size_t i = 0; i < items.num; i++)
		obs_sceneitem_release(items.array[i]);
	da_free(items);
}
