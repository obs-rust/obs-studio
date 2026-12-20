#include "libobs/build/libobs.pch.h"

/* The scene item coordinate wrappers, moved verbatim out of obs-scene.c.h
 * (#7344), kept for the C reference (group libobs.ported-scenes-item-coords),
 * where obs-scenes-item-coords-entry.c.h gives them the
 * obs_scene_item_coords_*() symbols and their dimension read. The hybrid runs
 * the Rust port (obs-scene::item_coords) over
 * obs-scenes-item-coords-fields.c.h, whose static wrappers keep the names for
 * the set_info2, bounds, info getter, transform update, save and add paths. */

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_pos_from_absolute(dst, v, x, y);
}

static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_pos_to_absolute(dst, v, x, y,
				  obs_scene_coords_nudge(item->is_group, item->parent && item->parent->is_group));
}

static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_size_from_absolute(dst, v, y);
}

static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_size_to_absolute(dst, v, y,
				   obs_scene_coords_nudge(item->is_group, item->parent && item->parent->is_group));
}

/* Return item's scale value scaled from original to current canvas size. */
static inline void item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	/* Groups will themselves resize so their items do not need to be
	 * rescaled manually. Nested scenes will use the updated canvas
	 * resolution, so they also don't need manual adjustment. */
	if (obs_scene_coords_keep_scale(item->is_group, item->is_scene)) {
		vec2_copy(dst, &item->scale);
		return;
	}

	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_item_canvas_scale(dst, &item->scale, y, item->scale_ref.y);
}

/* Return scale value scaled to original canvas size. */
static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	if (obs_scene_coords_keep_scale(item->is_group, item->is_scene)) {
		vec2_copy(dst, v);
		return;
	}

	float x, y;
	get_scene_dimensions(item, &x, &y);
	obs_scene_item_relative_scale(dst, v, y, item->scale_ref.y);
}
