#include "libobs/build/libobs.pch.h"

/* obs_sceneitem_set_info2() and its helper, moved verbatim from
 * obs-scene.c.h (#6027). Existing scene dependencies, defined in this unity
 * group: the item fields lock, the relative conversions and the update
 * dispatch of obs-scene.c.h, and the bounds type check of
 * obs-scene-item-bounds-setters-fields.c.h. */
static inline obs_scene_t *item_fields_lock(const obs_sceneitem_t *item);
static inline void item_fields_unlock(obs_scene_t *scene);
static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline enum obs_bounds_type valid_bounds_type(int64_t type);
static void scene_item_bounds_update_transform(obs_sceneitem_t *item);

#define do_update_transform(item) scene_item_bounds_update_transform(item)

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
