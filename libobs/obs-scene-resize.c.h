#include "libobs/build/libobs.pch.h"

/* resize_scene_base(), resize_scene() and resize_group(), moved verbatim out
 * of obs-scene.c.h, kept for the C reference (group
 * libobs.ported-scene-resize), where obs_scene_resize() and
 * obs_scene_resize_group() in obs-scene-resize-entry.c.h call them. The
 * hybrid runs the Rust port (obs-scene::scene_resize, #7084) over
 * obs-scene-resize-fields.c.h. scene_store_size() and size_from_absolute()
 * are static in obs-scene.c.h, in libobs.core-source, which
 * obs-scene-resize-fields.c.h hands over. */
void obs_scene_resize_store_size(obs_scene_t *scene, uint32_t cx, uint32_t cy);
void obs_scene_resize_size_from_absolute(struct vec2 *dst, const struct vec2 *v, const obs_sceneitem_t *item);

#define scene_store_size obs_scene_resize_store_size
#define size_from_absolute obs_scene_resize_size_from_absolute

/* The fold and the size are obs-scene-extent.c.h. The scene still walks
 * its items and still shifts the children so the content starts at the
 * origin. */

static bool resize_scene_base(obs_scene_t *scene, struct vec2 *minv, struct vec2 *maxv, struct vec2 *scale)
{
	obs_scene_extent_init(minv, maxv);

	obs_sceneitem_t *item = scene->first_item;
	if (!item) {
		scene_store_size(scene, 0, 0);
		return false;
	}

	while (item) {
		obs_scene_extent_add(minv, maxv, &item->box_transform);
		item = item->next;
	}

	item = scene->first_item;
	if (item) {
		struct vec2 minv_rel;
		if (!item->absolute_coordinates)
			size_from_absolute(&minv_rel, minv, item);
		else
			vec2_copy(&minv_rel, minv);

		while (item) {
			vec2_sub(&item->pos, &item->pos, &minv_rel);
			update_item_transform(item, false);
			item = item->next;
		}
	}

	uint32_t cx;
	uint32_t cy;
	obs_scene_extent_size(scale, &cx, &cy, minv, maxv);
	scene_store_size(scene, cx, cy);
	return true;
}

static void resize_scene(obs_scene_t *scene)
{
	struct vec2 minv;
	struct vec2 maxv;
	struct vec2 scale;
	resize_scene_base(scene, &minv, &maxv, &scale);
}

/* assumes group scene and parent scene is locked */
static void resize_group(obs_sceneitem_t *group, bool scene_resize)
{
	obs_scene_t *scene = group->source->context.data;
	struct vec2 minv;
	struct vec2 maxv;
	struct vec2 scale;

	if (os_atomic_load_long(&group->defer_group_resize) > 0)
		return;

	if (!resize_scene_base(scene, &minv, &maxv, &scale))
		return;

	if (group->bounds_type == OBS_BOUNDS_NONE && !scene_resize) {
		/* The children were shifted so the content starts at the group's
		 * origin; move the group so the content stays where it was on
		 * screen. The new position is measured with the new transform
		 * rather than derived from the content size, because the group
		 * draws with its size rounded (ceil, scale, integer halves for
		 * centred alignment) and any difference would add up with every
		 * resize (obsproject/obs-studio#9298). */
		struct vec2 target;
		struct vec2 now;
		struct vec2 delta;

		vec2_copy(&target, &minv);
		obs_scene_transform_val(&target, &group->draw_transform);

		update_item_transform(group, false);

		vec2_zero(&now);
		obs_scene_transform_val(&now, &group->draw_transform);

		vec2_sub(&delta, &target, &now);
		if (!group->absolute_coordinates)
			size_from_absolute(&delta, &delta, group);
		vec2_add(&group->pos, &group->pos, &delta);
	}

	os_atomic_set_bool(&group->update_group_resize, false);

	update_item_transform(group, false);
}

#undef size_from_absolute
#undef scene_store_size
