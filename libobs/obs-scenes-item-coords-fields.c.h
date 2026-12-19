#include "libobs/build/libobs.pch.h"

/* The reads of the scene item coordinate wrappers (#7344), which the Rust
 * obs_scene_item_coords_*() decide over; C keeps the item's group and nested
 * scene flags, its parent's group flag, its scale and scale_ref height and
 * the dimension read (the static get_scene_dimensions() of
 * obs-scenes-scene-dimensions-fields.c.h, later in this unity group), so no
 * layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * The statics stay here under their names for the set_info2, bounds, info
 * getter, transform update, save and add paths, which declare them. The C
 * reference's obs-scenes-item-coords-entry.c.h gives the originals the same
 * symbols and reaches the dimension read through
 * obs_scene_item_coords_dimensions() here. */
static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y);

void obs_scene_item_coords_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_scene_item_coords_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_scene_item_coords_dimensions(const obs_sceneitem_t *item, float *x, float *y);
bool obs_scene_item_coords_is_group(const obs_sceneitem_t *item);
bool obs_scene_item_coords_is_scene(const obs_sceneitem_t *item);
bool obs_scene_item_coords_parent_is_group(const obs_sceneitem_t *item);
void obs_scene_item_coords_scale(const obs_sceneitem_t *item, struct vec2 *dst);
float obs_scene_item_coords_scale_ref_y(const obs_sceneitem_t *item);

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_pos_from_absolute(dst, v, item);
}

static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_pos_to_absolute(dst, v, item);
}

static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_size_from_absolute(dst, v, item);
}

static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_size_to_absolute(dst, v, item);
}

static inline void item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_canvas_scale(dst, item);
}

static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_item_coords_relative_scale(dst, v, item);
}

void obs_scene_item_coords_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	get_scene_dimensions(item, x, y);
}

bool obs_scene_item_coords_is_group(const obs_sceneitem_t *item)
{
	return item->is_group;
}

bool obs_scene_item_coords_is_scene(const obs_sceneitem_t *item)
{
	return item->is_scene;
}

bool obs_scene_item_coords_parent_is_group(const obs_sceneitem_t *item)
{
	return item->parent && item->parent->is_group;
}

void obs_scene_item_coords_scale(const obs_sceneitem_t *item, struct vec2 *dst)
{
	vec2_copy(dst, &item->scale);
}

float obs_scene_item_coords_scale_ref_y(const obs_sceneitem_t *item)
{
	return item->scale_ref.y;
}
