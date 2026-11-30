#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_set_info2() and its helper, moved verbatim from
 * obs-scene.c.h (#6027). Existing scene dependencies: the item fields lock
 * of obs-scene.c.h, the bounds setters' size conversion, update dispatch
 * and bounds type check (obs-scene-item-bounds-setters-fields.c.h), and the
 * position and scale conversions of obs-scene-item-set-info2-fields.c.h. */
obs_scene_t *obs_sceneitem_fields_lock(const obs_sceneitem_t *item);
void obs_sceneitem_fields_unlock(obs_scene_t *scene);
void obs_sceneitem_pos_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_bounds_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_scale_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_bounds_update_transform(obs_sceneitem_t *item);
enum obs_bounds_type obs_scene_bounds_valid_type(int64_t type);

#define item_fields_lock obs_sceneitem_fields_lock
#define item_fields_unlock obs_sceneitem_fields_unlock
#define pos_from_absolute obs_sceneitem_pos_canvas_write
#define size_from_absolute obs_sceneitem_bounds_size_from_absolute
#define item_relative_scale obs_sceneitem_scale_canvas_write
#define valid_bounds_type obs_scene_bounds_valid_type
#define do_update_transform(item) obs_sceneitem_bounds_update_transform(item)

static inline void scene_item_set_info_internal(obs_sceneitem_t *item, const struct obs_transform_info *info)
{
	if (!item->absolute_coordinates) {
		pos_from_absolute(&item->pos, &info->pos, item);
		size_from_absolute(&item->bounds, &info->bounds, item);
		if (isfinite(info->scale.x) && isfinite(info->scale.y)) {
			item_relative_scale(&item->scale, &info->scale, item);
		}
	} else {
		item->pos = info->pos;
		item->bounds = info->bounds;
		if (isfinite(info->scale.x) && isfinite(info->scale.y)) {
			item->scale = info->scale;
		}
	}

	item->rot = info->rot;
	item->align = info->alignment;
	item->bounds_type = valid_bounds_type(info->bounds_type);
	item->bounds_align = info->bounds_alignment;
}

void obs_sceneitem_set_info2(obs_sceneitem_t *item, const struct obs_transform_info *info)
{
	if (item && info) {
		obs_scene_t *scene = item_fields_lock(item);
		scene_item_set_info_internal(item, info);
		item->crop_to_bounds = info->crop_to_bounds;
		item_fields_unlock(scene);
		do_update_transform(item);
	}
}

#undef do_update_transform
#undef valid_bounds_type
#undef item_relative_scale
#undef size_from_absolute
#undef pos_from_absolute
#undef item_fields_unlock
#undef item_fields_lock
