#include "libobs/build/libobs.pch.h"

/* get_ungrouped_transform(), remove_group_transform() and
 * apply_group_transform(), moved verbatim out of obs-scene.c.h (#7234), kept
 * for the C reference (group libobs.ported-scenes-group-item-transform),
 * where obs-scenes-group-item-transform-entry.c.h gives them the coordinate
 * conversions of obs-scene.c.h and the obs_scene_group_item_*_run() symbols.
 * The hybrid runs the Rust port (obs-scene::group_item_transform) over
 * obs-scenes-group-item-transform-fields.c.h, whose static wrappers keep the
 * three names for the save, group add/remove, ungroup, insert-group and
 * reorder adapters. */

/* The matrix math is obs-scene-group-transform.c.h. The scene still reads
 * the item, still converts absolute and relative coordinates, and still
 * decides whether to invert the group's draw transform. */

static void get_ungrouped_transform(obs_sceneitem_t *group, obs_sceneitem_t *item, struct vec2 *pos, struct vec2 *scale,
				    float *rot)
{
	struct vec2 scale_abs;
	struct vec2 pos_abs;

	if (item->absolute_coordinates) {
		vec2_copy(&scale_abs, scale);
		vec2_copy(&pos_abs, pos);
	} else {
		size_to_absolute(&scale_abs, scale, item);
		pos_to_absolute(&pos_abs, pos, item);
	}

	obs_scene_group_transform(&group->draw_transform, &pos_abs, &scale_abs, rot, group->rot);

	if (item->absolute_coordinates) {
		vec2_copy(scale, &scale_abs);
		vec2_copy(pos, &pos_abs);
	} else {
		size_from_absolute(scale, &scale_abs, item);
		pos_from_absolute(pos, &pos_abs, item);
	}
}

static void remove_group_transform(obs_sceneitem_t *group, obs_sceneitem_t *item)
{
	obs_scene_t *parent = item->parent;
	if (!parent || !group)
		return;

	get_ungrouped_transform(group, item, &item->pos, &item->scale, &item->rot);

	update_item_transform(item, false);
}

static void apply_group_transform(obs_sceneitem_t *item, obs_sceneitem_t *group)
{
	struct matrix4 transform;
	struct vec2 scale_abs;
	struct vec2 pos_abs;
	float rot;

	if (item->absolute_coordinates) {
		vec2_copy(&scale_abs, &item->scale);
		vec2_copy(&pos_abs, &item->pos);
	} else {
		size_to_absolute(&scale_abs, &item->scale, item);
		pos_to_absolute(&pos_abs, &item->pos, item);
	}

	matrix4_inv(&transform, &group->draw_transform);

	rot = item->rot;
	obs_scene_group_transform(&transform, &pos_abs, &scale_abs, &rot, -group->rot);

	if (item->absolute_coordinates) {
		vec2_copy(&item->scale, &scale_abs);
		vec2_copy(&item->pos, &pos_abs);
	} else {
		size_from_absolute(&item->scale, &scale_abs, item);
		pos_from_absolute(&item->pos, &pos_abs, item);
	}
	item->rot = rot;

	update_item_transform(item, false);
}
