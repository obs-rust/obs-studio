#include "libobs/build/libobs.pch.h"

/* The fields and locks of sceneitems_check2() and build_current_order_info()
 * (#7224), which the Rust obs_scene_reorder_check_run() walks in the
 * original's order; C keeps the scenes' and items' layout (the list links,
 * the group flag and the group source's context data) and full_lock() and
 * full_unlock() of obs-scene.c.h, earlier in this group, so no layout is
 * mirrored. Hidden in libobs: not EXPORT.
 *
 * sceneitems_check2() stays static here for obs_scene_reorder_items2_check()
 * of obs-scene-reorder-items2-fields.c.h, which declares it. The C
 * reference's obs-scenes-reorder-check-entry.c.h gives the original the same
 * symbol, and calls obs_scene_reorder_check_full_lock() and
 * obs_scene_reorder_check_full_unlock() for the two statics of obs-scene.c.h
 * the original names. */
int obs_scene_reorder_check_run(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size);

obs_sceneitem_t *obs_scene_reorder_check_first_item(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_reorder_check_next(const obs_sceneitem_t *item);
bool obs_scene_reorder_check_is_group(const obs_sceneitem_t *item);
obs_scene_t *obs_scene_reorder_check_group_scene(const obs_sceneitem_t *item);
void obs_scene_reorder_check_full_lock(obs_scene_t *scene);
void obs_scene_reorder_check_full_unlock(obs_scene_t *scene);

/* An enum obs_scene_item_order_check value (obs_scene_item_order_reorder_check()). */
static inline int sceneitems_check2(obs_scene_t *scene, struct obs_sceneitem_order_info *items, size_t size)
{
	return obs_scene_reorder_check_run(scene, items, size);
}

obs_sceneitem_t *obs_scene_reorder_check_first_item(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_reorder_check_next(const obs_sceneitem_t *item)
{
	return item->next;
}

bool obs_scene_reorder_check_is_group(const obs_sceneitem_t *item)
{
	return item->is_group;
}

obs_scene_t *obs_scene_reorder_check_group_scene(const obs_sceneitem_t *item)
{
	return item->source->context.data;
}

void obs_scene_reorder_check_full_lock(obs_scene_t *scene)
{
	full_lock(scene);
}

void obs_scene_reorder_check_full_unlock(obs_scene_t *scene)
{
	full_unlock(scene);
}
