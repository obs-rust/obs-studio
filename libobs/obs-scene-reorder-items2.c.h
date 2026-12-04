#include "libobs/build/libobs.pch.h"

/* obs_scene_reorder_items2(), moved verbatim from obs-scene.c.h (#6064); the
 * C reference compiles it in its own group. full_lock(), full_unlock(),
 * obs_scene_addref(), signal_reorder(), move_would_recurse(),
 * move_active_child(), remove_group_transform(), apply_group_transform(),
 * resize_group(), sceneitems_check2(), get_sceneitem_parent_group() and
 * obs_sceneitem_move_hotkeys() are static in obs-scene.c.h, in
 * libobs.core-source, which obs-scene-reorder-items2-fields.c.h hands over. */
void obs_scene_reorder_items2_lock(obs_scene_t *scene);
void obs_scene_reorder_items2_unlock(obs_scene_t *scene);
void obs_scene_reorder_items2_addref(obs_scene_t *scene);
void obs_scene_reorder_items2_signal(struct obs_scene_item *item);
bool obs_scene_reorder_items2_would_recurse(obs_scene_t *to, obs_sceneitem_t *item);
void obs_scene_reorder_items2_move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item);
void obs_scene_reorder_items2_remove_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_scene_reorder_items2_apply_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);
void obs_scene_reorder_items2_resize(obs_sceneitem_t *group, bool scene_resize);
int obs_scene_reorder_items2_check(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);
obs_sceneitem_t *obs_scene_reorder_items2_parent_group(obs_scene_t *scene, obs_sceneitem_t *group_subitem);
void obs_scene_reorder_items2_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item);

#define full_lock obs_scene_reorder_items2_lock
#define full_unlock obs_scene_reorder_items2_unlock
#define obs_scene_addref obs_scene_reorder_items2_addref
#define signal_reorder obs_scene_reorder_items2_signal
#define move_would_recurse obs_scene_reorder_items2_would_recurse
#define move_active_child obs_scene_reorder_items2_move_active_child
#define remove_group_transform obs_scene_reorder_items2_remove_transform
#define apply_group_transform obs_scene_reorder_items2_apply_transform
#define resize_group obs_scene_reorder_items2_resize
#define sceneitems_check2 obs_scene_reorder_items2_check
#define get_sceneitem_parent_group obs_scene_reorder_items2_parent_group
#define obs_sceneitem_move_hotkeys obs_scene_reorder_items2_move_hotkeys

bool obs_scene_reorder_items2(obs_scene_t *scene, struct obs_sceneitem_order_info *item_order, size_t item_order_size)
{
	if (!scene || !item_order_size || !item_order)
		return false;

	for (size_t i = 0; i < item_order_size; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		if (!info->group || !info->item || !info->group->is_group)
			continue;

		obs_scene_t *sub_scene = info->group->source->context.data;
		if (info->item->parent != sub_scene && move_would_recurse(sub_scene, info->item)) {
			blog(LOG_WARNING, "Not reordering: '%s' cannot go into group '%s', which it contains",
			     obs_source_get_name(info->item->source), obs_source_get_name(info->group->source));
			return false;
		}
	}

	scene = obs_scene_get_ref(scene);
	if (!scene)
		return false;

	full_lock(scene);

	if (sceneitems_check2(scene, item_order, item_order_size) != OBS_SCENE_ITEM_ORDER_APPLY) {
		full_unlock(scene);
		obs_scene_release(scene);
		return false;
	}

	for (size_t i = 0; i < item_order_size; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		if (!info->item->is_group) {
			obs_sceneitem_t *group = get_sceneitem_parent_group(scene, info->item);
			remove_group_transform(group, info->item);
		}
	}

	scene->first_item = item_order[0].item;

	obs_sceneitem_t *prev = NULL;
	for (size_t i = 0; i < item_order_size; i++) {
		struct obs_sceneitem_order_info *info = &item_order[i];
		obs_sceneitem_t *item = info->item;

		if (info->item->is_group) {
			obs_sceneitem_t *sub_prev = NULL;
			obs_scene_t *sub_scene = info->item->source->context.data;
			size_t head = i;

			sub_scene->first_item = NULL;

			obs_scene_addref(sub_scene);
			full_lock(sub_scene);

			for (i++; obs_scene_item_order_in_group_run(item_order, item_order_size, head, i); i++) {
				struct obs_sceneitem_order_info *sub_info = &item_order[i];
				obs_sceneitem_t *sub_item = sub_info->item;

				if (!sub_scene->first_item)
					sub_scene->first_item = sub_item;

				/* Move hotkeys into group */
				obs_sceneitem_move_hotkeys(sub_scene, sub_item);

				sub_item->prev = sub_prev;
				sub_item->next = NULL;
				move_active_child(sub_item->parent, sub_scene, sub_item);
				sub_item->parent = sub_scene;

				if (sub_prev)
					sub_prev->next = sub_item;

				apply_group_transform(sub_info->item, sub_info->group);

				sub_prev = sub_item;
			}
			i--;

			resize_group(info->item, false);
			full_unlock(sub_scene);
			obs_scene_release(sub_scene);
		}

		/* Move item hotkeys out of group */
		if (item->parent && obs_scene_is_group(item->parent))
			obs_sceneitem_move_hotkeys(scene, item);

		item->prev = prev;
		item->next = NULL;
		move_active_child(item->parent, scene, item);
		item->parent = scene;

		if (prev)
			prev->next = item;

		prev = item;
	}

	full_unlock(scene);

	signal_reorder(scene->first_item);
	obs_scene_release(scene);
	return true;
}

#undef obs_sceneitem_move_hotkeys
#undef get_sceneitem_parent_group
#undef sceneitems_check2
#undef resize_group
#undef apply_group_transform
#undef remove_group_transform
#undef move_active_child
#undef move_would_recurse
#undef signal_reorder
#undef obs_scene_addref
#undef full_unlock
#undef full_lock
