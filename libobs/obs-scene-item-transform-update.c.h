#include "libobs/build/libobs.pch.h"

/* calculate_bounds_data(), calc_cx(), calc_cy(), log_matrix(),
 * compute_item_transform(), update_item_transform(),
 * item_needs_transform_update() and scene_size_changed(), moved out of
 * obs-scene.c.h for the port.
 *
 * Four steps stay in obs-scene.c.h and are reached from here: the canvas
 * conversions of the item's scale, position and bounds, through the private
 * seams it defines (obs_sceneitem_scale_canvas_read(),
 * obs_sceneitem_pos_canvas_read() and obs_sceneitem_size_canvas_read()), and
 * the item_transform signal, through
 * obs_scene_item_transform_update_signal() of
 * obs-scene-item-transform-update-fields.c.h, which is what the Rust shims
 * reach too. Every other call is the function of that name. The bodies are
 * the original's byte for byte, except that update_item_transform() sends its
 * calldata through that adapter instead of building it here.
 *
 * obs-scene-item-transform-update.h declares the five functions obs-scene.c.h
 * calls, and the precompiled header pulls it in. */

#define video_lock(scene) pthread_mutex_lock(&scene->video_mutex)
#define video_unlock(scene) pthread_mutex_unlock(&scene->video_mutex)

/* Private conversion boundaries of obs-scene.c.h: the scene/canvas dimension
 * path stays there. */
void obs_sceneitem_scale_canvas_read(struct vec2 *dst, const obs_sceneitem_t *item);
void obs_sceneitem_pos_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_sceneitem_size_canvas_read(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
#define item_canvas_scale obs_sceneitem_scale_canvas_read
#define pos_to_absolute obs_sceneitem_pos_canvas_read
#define size_to_absolute obs_sceneitem_size_canvas_read

/* obs-scene-item-transform-update-fields.c.h's adapter for signal_parent(). */
void obs_scene_item_transform_update_signal(struct obs_scene_item *item);

/* obs-scene.c.h's size callbacks, later in this core unity group. */
uint32_t scene_getwidth(void *data);
uint32_t scene_getheight(void *data);

static void calculate_bounds_data(struct obs_scene_item *item, struct vec2 *origin, struct vec2 *scale, uint32_t *cx,
				  uint32_t *cy)
{
	struct vec2 bounds;
	if (item->absolute_coordinates)
		vec2_copy(&bounds, &item->bounds);
	else
		size_to_absolute(&bounds, &item->bounds, item);

	obs_bounds_place(item->bounds_type, &bounds, origin, scale, cx, cy, item->bounds_align, item->crop_to_bounds,
			 &item->bounds_crop);
}

uint32_t calc_cx(const struct obs_scene_item *item, uint32_t width)
{
	return obs_scene_cropped_size(width, item->crop.left, item->crop.right, item->bounds_crop.left,
				      item->bounds_crop.right);
}

uint32_t calc_cy(const struct obs_scene_item *item, uint32_t height)
{
	return obs_scene_cropped_size(height, item->crop.top, item->crop.bottom, item->bounds_crop.top,
				      item->bounds_crop.bottom);
}

#ifdef DEBUG_TRANSFORM
static inline void log_matrix(const struct matrix4 *mat, const char *name)
{
	blog(LOG_DEBUG,
	     "Matrix \"%s\":\n"
	     "┏ %9.4f %9.4f %9.4f %9.4f ┓\n"
	     "┃ %9.4f %9.4f %9.4f %9.4f ┃\n"
	     "┃ %9.4f %9.4f %9.4f %9.4f ┃\n"
	     "┗ %9.4f %9.4f %9.4f %9.4f ┛",
	     name, mat->x.x, mat->x.y, mat->x.z, mat->x.w, mat->y.x, mat->y.y, mat->y.z, mat->y.w, mat->z.x, mat->z.y,
	     mat->z.z, mat->z.w, mat->t.x, mat->t.y, mat->t.z, mat->t.w);
}
#endif

/* Needs the parent's video lock: the graphics thread reads the results.
 * The composition is obs-scene-item-transform.c.h, in steps; each
 * get_scene_dimensions() read and each float-to-integer cast stays here,
 * between them. */
static void compute_item_transform(struct obs_scene_item *item, uint32_t width, uint32_t height, bool update_tex)
{
	struct obs_scene_item_transform_size size;
	uint32_t cx;
	uint32_t cy;
	struct vec2 base_origin;
	struct vec2 origin;
	struct vec2 scale;
	struct vec2 position;

	/* Reset bounds crop, adjust crop on nested scenes (if any) */
	size = obs_scene_item_transform_prepare(&item->crop, &item->bounds_crop, &item->last_width, &item->last_height,
						width, height, update_tex && item->is_scene);
	cx = size.cx;
	cy = size.cy;

	width = cx;
	height = cy;

	vec2_zero(&base_origin);
	vec2_zero(&origin);

	if (!item->absolute_coordinates) {
		item_canvas_scale(&scale, item);
		pos_to_absolute(&position, &item->pos, item);
	} else {
		scale = item->scale;
		position = item->pos;
	}

	/* ----------------------- */

	if (obs_scene_item_transform_bounded((int)item->bounds_type)) {
		calculate_bounds_data(item, &origin, &scale, &cx, &cy);
	} else {
		/* Keep the scaled size signed: a flipped item's product is
		 * negative, and converting a negative float straight to uint32_t
		 * is undefined in C (x86-64 wraps it, arm64 saturates it to 0,
		 * which placed the item half or all of its size away there;
		 * #2637). Truncating through int32_t is defined for the sizes a
		 * scene item has and gives x86-64's placement on every
		 * architecture. */
		cx = (uint32_t)(int32_t)((float)cx * scale.x);
		cy = (uint32_t)(int32_t)((float)cy * scale.y);
	}

	add_alignment(&origin, item->align, (int)cx, (int)cy);

	obs_scene_item_transform_matrix(&item->draw_transform, &scale, &origin, item->rot, &position);

#ifdef DEBUG_TRANSFORM
	blog(LOG_DEBUG, "Transform updated for \"%s\":", obs_source_get_name(item->source));
	log_matrix(&item->draw_transform, "draw_transform");
#endif

	item->output_scale = scale;

	/* ----------------------- */

	if (obs_scene_item_transform_bounded((int)item->bounds_type)) {
		if (!item->absolute_coordinates)
			size_to_absolute(&scale, &item->bounds, item);
		else
			vec2_copy(&scale, &item->bounds);
	} else {
		obs_scene_item_transform_box_scale(&scale, width, height);
	}

	item->box_scale = scale;

	add_alignment(&base_origin, item->align, (int)scale.x, (int)scale.y);

	obs_scene_item_transform_matrix(&item->box_transform, &scale, &base_origin, item->rot, &position);

#ifdef DEBUG_TRANSFORM
	log_matrix(&item->draw_transform, "box_transform");
#endif
}

/* Setters call this on their own thread while the graphics thread renders,
 * so the transform is computed under the parent's video lock (recursive: the
 * render path already holds it). The source size is read before locking, as
 * get_width can reach plugin code, and item_transform is sent after
 * unlocking, as its handlers can enter graphics, which the render thread
 * holds while it takes the video lock (#2115). */
void update_item_transform(struct obs_scene_item *item, bool update_tex)
{
	if (os_atomic_load_long(&item->defer_update) > 0)
		return;

	uint32_t width = obs_source_get_width(item->source);
	uint32_t height = obs_source_get_height(item->source);

	obs_scene_t *scene = item->parent;
	if (scene)
		video_lock(scene);
	compute_item_transform(item, width, height, update_tex);
	if (scene)
		video_unlock(scene);

	obs_scene_item_transform_update_signal(item);

	if (!update_tex)
		return;

	os_atomic_set_bool(&item->update_transform, false);
}

/* Whether the item's transform is computed again on this walk
 * (obs_scene_transform_update_item()). The source size is read only when the
 * update_transform flag is clear, as the original || stopped at the flag. */
bool item_needs_transform_update(struct obs_scene_item *item, bool scene_size_changed)
{
	bool update_transform = os_atomic_load_bool(&item->update_transform);
	uint32_t width = 0;
	uint32_t height = 0;

	if (!update_transform) {
		width = obs_source_get_width(item->source);
		height = obs_source_get_height(item->source);
	}

	return obs_scene_transform_update_item(update_transform, item->last_width, item->last_height, width, height,
					       scene_size_changed);
}

bool scene_size_changed(obs_scene_t *scene)
{
	uint32_t width = scene_getwidth(scene);
	uint32_t height = scene_getheight(scene);

	return obs_scene_transform_update_scene_size(&scene->last_width, &scene->last_height, width, height);
}

#undef video_lock
#undef video_unlock
#undef item_canvas_scale
#undef pos_to_absolute
#undef size_to_absolute
