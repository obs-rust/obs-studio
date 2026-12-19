#include "libobs/build/libobs.pch.h"

/* The fields and calls of get_ungrouped_transform(), remove_group_transform()
 * and apply_group_transform() (#7234), which the Rust
 * obs_scene_group_item_*_run() decide over; C keeps the item and group
 * fields, the coordinate conversions of obs-scene.c.h (earlier in this unity
 * group), matrix4_inv(), obs_scene_group_transform() and
 * update_item_transform(), so no layout is mirrored. Hidden in libobs: not
 * EXPORT.
 *
 * The three stay static here for obs-scene-save-fields.c.h,
 * obs-sceneitem-group-add-remove-fields.c.h,
 * obs-sceneitem-group-ungroup-fields.c.h, obs-scene-insert-group-fields.c.h
 * and obs-scene-reorder-items2-fields.c.h, which declare them. The C
 * reference's obs-scenes-group-item-transform-entry.c.h gives the originals
 * the same symbols and reaches the conversions through the four
 * obs_scene_group_item_*_absolute() below. */
void obs_scene_group_item_ungrouped_run(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot);
void obs_scene_group_item_remove_run(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_scene_group_item_apply_run(obs_sceneitem_t *item, obs_sceneitem_t *group);

bool obs_scene_group_item_absolute(const obs_sceneitem_t *item);
bool obs_scene_group_item_has_parent(const obs_sceneitem_t *item);
void obs_scene_group_item_read(const obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale, float *rot);
void obs_scene_group_item_write(obs_sceneitem_t *item, const struct vec2 *pos, const struct vec2 *scale, float rot);
void obs_scene_group_item_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_draw_transform(const obs_sceneitem_t *group, struct matrix4 *dst);
void obs_scene_group_item_invert(struct matrix4 *dst, const struct matrix4 *m);
float obs_scene_group_item_rot(const obs_sceneitem_t *group);
void obs_scene_group_item_fold(const struct matrix4 *m, struct vec2 *pos, struct vec2 *scale, float *rot,
			       float rot_delta);
void obs_scene_group_item_update(obs_sceneitem_t *item);

static inline void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					   struct vec2 *scale, float *rot)
{
	obs_scene_group_item_ungrouped_run(group, item, pos, scale, rot);
}

static inline void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	obs_scene_group_item_remove_run(group, item);
}

static inline void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	obs_scene_group_item_apply_run(item, group);
}

bool obs_scene_group_item_absolute(const obs_sceneitem_t *item)
{
	return item->absolute_coordinates;
}

bool obs_scene_group_item_has_parent(const obs_sceneitem_t *item)
{
	return item->parent != NULL;
}

void obs_scene_group_item_read(const obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale, float *rot)
{
	vec2_copy(pos, &item->pos);
	vec2_copy(scale, &item->scale);
	*rot = item->rot;
}

void obs_scene_group_item_write(obs_sceneitem_t *item, const struct vec2 *pos, const struct vec2 *scale, float rot)
{
	vec2_copy(&item->pos, pos);
	vec2_copy(&item->scale, scale);
	item->rot = rot;
}

void obs_scene_group_item_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_to_absolute(dst, v, item);
}

void obs_scene_group_item_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_to_absolute(dst, v, item);
}

void obs_scene_group_item_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_from_absolute(dst, v, item);
}

void obs_scene_group_item_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	pos_from_absolute(dst, v, item);
}

void obs_scene_group_item_draw_transform(const obs_sceneitem_t *group, struct matrix4 *dst)
{
	matrix4_copy(dst, &group->draw_transform);
}

void obs_scene_group_item_invert(struct matrix4 *dst, const struct matrix4 *m)
{
	matrix4_inv(dst, m);
}

float obs_scene_group_item_rot(const obs_sceneitem_t *group)
{
	return group->rot;
}

void obs_scene_group_item_fold(const struct matrix4 *m, struct vec2 *pos, struct vec2 *scale, float *rot,
			       float rot_delta)
{
	obs_scene_group_transform(m, pos, scale, rot, rot_delta);
}

void obs_scene_group_item_update(obs_sceneitem_t *item)
{
	update_item_transform(item, false);
}
