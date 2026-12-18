#include "libobs/build/libobs.pch.h"

/* remove_all_items(): the walk that empties a scene (#7184), run by the
 * scene and group types' destroy (scene_destroy()) and by scene_load(),
 * moved verbatim from obs-scene.c.h. It sorts after obs-scene.c.h in the
 * core-source unity group, which declares it, so the file-local
 * obs_scene_item_ptr_array_t, full_lock(), full_unlock() and
 * obs_sceneitem_remove_internal() are in scope. */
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
