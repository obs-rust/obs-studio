#include "libobs/build/libobs.pch.h"

/* The C reference's obs_scene_group_item_*_run(), which the statics of
 * obs-scenes-group-item-transform-fields.c.h call: the original statics of
 * obs-scenes-group-item-transform.c.h, later in this group (#7234). The
 * hybrid's are the Rust ones. The originals call the coordinate conversions
 * of obs-scene.c.h, which is not in this group: they reach them through the
 * live adapter's obs_scene_group_item_*_absolute(). */
void obs_scene_group_item_ungrouped_run(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot);
void obs_scene_group_item_remove_run(obs_sceneitem_t *group, obs_sceneitem_t *item);
void obs_scene_group_item_apply_run(obs_sceneitem_t *item, obs_sceneitem_t *group);

void obs_scene_group_item_size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_group_item_pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

static inline void size_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_group_item_size_to_absolute(dst, v, item);
}

static inline void pos_to_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_group_item_pos_to_absolute(dst, v, item);
}

static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_group_item_size_from_absolute(dst, v, item);
}

static inline void pos_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	obs_scene_group_item_pos_from_absolute(dst, v, item);
}

static void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
				    float *rot);
static void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item);
static void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group);

void obs_scene_group_item_ungrouped_run(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos,
					struct vec2 *scale, float *rot)
{
	get_ungrouped_transform(group, item, pos, scale, rot);
}

void obs_scene_group_item_remove_run(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	remove_group_transform(group, item);
}

void obs_scene_group_item_apply_run(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	apply_group_transform(item, group);
}
