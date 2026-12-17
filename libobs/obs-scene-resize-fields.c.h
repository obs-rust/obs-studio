#include "libobs/build/libobs.pch.h"

/* The item and scene fields and the calls of resize_scene_base(),
 * resize_scene() and resize_group() (#7084), which the Rust
 * obs_scene_resize() and obs_scene_resize_group() run in the original's
 * order and decide which run; C keeps the items' and scenes' layout, the
 * atomics, scene_store_size(), size_from_absolute() and
 * update_item_transform(), so no layout is mirrored. The extent fold and the
 * point transform are Rust already (obs-scene::extent,
 * obs-scene::group_transform). Hidden in libobs: not EXPORT.
 *
 * resize_scene() and resize_group() stay static here for their callers in
 * this unity group: scene_video_render()'s prune pass in obs-scene.c.h and
 * the adapters of obs_scene_duplicate(), obs_scene_insert_group(),
 * obs_sceneitem_group_add_item()/_remove_item() and
 * obs_scene_reorder_items2(). scene_store_size() and size_from_absolute()
 * are static in obs-scene.c.h, later in this group. */
static inline void scene_store_size(struct obs_scene *scene, uint32_t cx, uint32_t cy);
static inline void size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

void obs_scene_resize(obs_scene_t *scene);
void obs_scene_resize_group(obs_sceneitem_t *group, bool scene_resize);

obs_sceneitem_t *obs_scene_resize_first(const obs_scene_t *scene);
obs_sceneitem_t *obs_scene_resize_next(const obs_sceneitem_t *item);
void obs_scene_resize_box_transform(const obs_sceneitem_t *item, struct matrix4 *transform);
void obs_scene_resize_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy);
bool obs_scene_resize_absolute(const obs_sceneitem_t *item);
void obs_scene_resize_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);
void obs_scene_resize_get_pos(const obs_sceneitem_t *item, struct vec2 *pos);
void obs_scene_resize_set_pos(obs_sceneitem_t *item, const struct vec2 *pos);
void obs_scene_resize_update_transform(obs_sceneitem_t *item);
obs_scene_t *obs_scene_resize_group_scene(const obs_sceneitem_t *group);
int64_t obs_scene_resize_deferred(const obs_sceneitem_t *group);
int obs_scene_resize_bounds_type(const obs_sceneitem_t *group);
void obs_scene_resize_draw_transform(const obs_sceneitem_t *group, struct matrix4 *transform);
void obs_scene_resize_done(obs_sceneitem_t *group);

static inline void resize_scene(obs_scene_t *scene)
{
	obs_scene_resize(scene);
}

/* assumes group scene and parent scene is locked */
static inline void resize_group(obs_sceneitem_t *group, bool scene_resize)
{
	obs_scene_resize_group(group, scene_resize);
}

obs_sceneitem_t *obs_scene_resize_first(const obs_scene_t *scene)
{
	return scene->first_item;
}

obs_sceneitem_t *obs_scene_resize_next(const obs_sceneitem_t *item)
{
	return item->next;
}

void obs_scene_resize_box_transform(const obs_sceneitem_t *item, struct matrix4 *transform)
{
	matrix4_copy(transform, &item->box_transform);
}

void obs_scene_resize_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy)
{
	scene_store_size(scene, cx, cy);
}

bool obs_scene_resize_absolute(const obs_sceneitem_t *item)
{
	return item->absolute_coordinates;
}

void obs_scene_resize_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item)
{
	size_from_absolute(dst, v, item);
}

void obs_scene_resize_get_pos(const obs_sceneitem_t *item, struct vec2 *pos)
{
	vec2_copy(pos, &item->pos);
}

void obs_scene_resize_set_pos(obs_sceneitem_t *item, const struct vec2 *pos)
{
	vec2_copy(&item->pos, pos);
}

void obs_scene_resize_update_transform(obs_sceneitem_t *item)
{
	update_item_transform(item, false);
}

obs_scene_t *obs_scene_resize_group_scene(const obs_sceneitem_t *group)
{
	return group->source->context.data;
}

int64_t obs_scene_resize_deferred(const obs_sceneitem_t *group)
{
	return (int64_t)os_atomic_load_long(&group->defer_group_resize);
}

int obs_scene_resize_bounds_type(const obs_sceneitem_t *group)
{
	return (int)group->bounds_type;
}

void obs_scene_resize_draw_transform(const obs_sceneitem_t *group, struct matrix4 *transform)
{
	matrix4_copy(transform, &group->draw_transform);
}

void obs_scene_resize_done(obs_sceneitem_t *group)
{
	os_atomic_set_bool(&group->update_group_resize, false);
}
