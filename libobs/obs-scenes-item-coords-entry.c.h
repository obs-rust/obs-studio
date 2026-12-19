#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_item_coords_*() entries, which the static
 * wrappers of obs-scenes-item-coords-fields.c.h call: the original statics of
 * obs-scenes-item-coords.c.h, later in this group (#7344). The hybrid's are
 * the Rust ones. The originals' get_scene_dimensions() forwards to the live
 * adapter, which calls the static of obs-scenes-scene-dimensions-fields.c.h,
 * so the originals run the same code as before. */
void obs_scene_item_coords_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_item_coords_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_scene_item_coords_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_scene_item_coords_dimensions(const obs_sceneitem_t *item, float *x, float *y);

static inline void get_scene_dimensions(const obs_sceneitem_t *item, float *x, float *y)
{
	obs_scene_item_coords_dimensions(item, x, y);
}

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void item_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item);
static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_scene_item_coords_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_from_absolute(dst, v, item);
}

void obs_scene_item_coords_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_to_absolute(dst, v, item);
}

void obs_scene_item_coords_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_from_absolute(dst, v, item);
}

void obs_scene_item_coords_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_to_absolute(dst, v, item);
}

void obs_scene_item_coords_canvas_scale(struct vec2 *dst, const obs_sceneitem_t *item)
{
	item_canvas_scale(dst, item);
}

void obs_scene_item_coords_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	item_relative_scale(dst, v, item);
}
