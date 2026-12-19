#include "libobs/build/libobs.pch.h"

/* move_active_child() and obs_sceneitem_move_hotkeys(), moved verbatim out
 * of obs-scene.c.h (#7287): the item state that follows an item into another
 * scene. obs_scene_reorder_items2(), obs_sceneitem_group_add_item(),
 * obs_sceneitem_group_remove_item() and obs_scene_insert_group() reach them
 * through their adapters, which declare the statics. */

/* A visible item's source is an active child of the scene that holds it.
 * When an item moves to another scene (into or out of a group), move that
 * relationship along, or activation and deactivation walk different trees and
 * the source's activate/show counts drift (obsproject/obs-studio#9961).
 * Add before removing so a source that stays on screen never drops to zero. */
static void move_active_child(obs_scene_t *from, obs_scene_t *to, obs_sceneitem_t *item)
{
	if (!obs_scene_item_order_moves_scene(from, to))
		return;

	if (!obs_scene_item_order_item_active(os_atomic_load_long(&item->active_refs)))
		return;

	if (to)
		obs_source_add_active_child(to->source, item->source);
	if (from)
		obs_source_remove_active_child(from->source, item->source);
}

static void obs_sceneitem_move_hotkeys(obs_scene_t *parent, obs_sceneitem_t *item)
{
	obs_data_array_t *data0 = NULL;
	obs_data_array_t *data1 = NULL;

	obs_hotkey_pair_save(item->toggle_visibility, &data0, &data1);
	obs_hotkey_pair_unregister(item->toggle_visibility);

	init_hotkeys(parent, item, obs_source_get_name(item->source));
	obs_hotkey_pair_load(item->toggle_visibility, data0, data1);

	obs_data_array_release(data0);
	obs_data_array_release(data1);
}
