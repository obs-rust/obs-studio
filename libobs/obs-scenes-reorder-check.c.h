#include "libobs/build/libobs.pch.h"

/* sceneitems_check2() and build_current_order_info(), moved verbatim out of
 * obs-scene.c.h, kept for the C reference (group
 * libobs.ported-scenes-reorder-check), where obs_scene_reorder_check_run() in
 * obs-scenes-reorder-check-entry.c.h calls it and gives it full_lock() and
 * full_unlock(). The hybrid runs the Rust port (obs-scene::scene_reorder_check,
 * #7224) over obs-scenes-reorder-check-fields.c.h. */
static void build_current_order_info(obs_scene_t *scene, struct obs_sceneitem_order_info **items_out, size_t *size_out)
{
	DARRAY(struct obs_sceneitem_order_info) items;
	da_init(items);

	obs_sceneitem_t *item = scene->first_item;
	while (item) {
		struct obs_sceneitem_order_info info = {0};
		info.item = item;
		da_push_back(items, &info);

		if (item->is_group) {
			obs_scene_t *sub_scene = item->source->context.data;

			full_lock(sub_scene);

			obs_sceneitem_t *sub_item = sub_scene->first_item;

			while (sub_item) {
				info.group = item;
				info.item = sub_item;
				da_push_back(items, &info);

				sub_item = sub_item->next;
			}

			full_unlock(sub_scene);
		}

		item = item->next;
	}

	*items_out = items.array;
	*size_out = items.num;
}

/* An enum obs_scene_item_order_check value (obs_scene_item_order_reorder_check()). */
static int sceneitems_check2(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	struct obs_sceneitem_order_info *cur_items;
	size_t cur_size;

	build_current_order_info(scene, &cur_items, &cur_size);
	int check = obs_scene_item_order_reorder_check(cur_items, cur_size, items, size);
	bfree(cur_items);
	return check;
}
