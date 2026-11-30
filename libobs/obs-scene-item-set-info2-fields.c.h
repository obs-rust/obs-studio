#include "libobs/build/libobs.pch.h"

/* Live adapter for obs_sceneitem_set_info2(), which is Rust in the hybrid
 * build (obs-scene::item_set_info2) and C in its own ported group. It wraps
 * the two relative conversions of obs-scene.c.h it needs beside the bounds
 * setters' (obs-scene-item-bounds-setters-fields.c.h): the position and the
 * scale, both defined later in this unity group. */
static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
static inline void item_relative_scale(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_sceneitem_pos_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_scale_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_sceneitem_pos_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_from_absolute(dst, v, item);
}

void obs_sceneitem_scale_canvas_write(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	item_relative_scale(dst, v, item);
}
