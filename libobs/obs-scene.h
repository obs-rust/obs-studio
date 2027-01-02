/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include "obs.h"
#include "util/threading.h"
#include "graphics/matrix4.h"
#include "obs-scene-audio-actions.h"
#include "obs-scene-crop.h"
#include "obs-scene-extent.h"

#include <limits.h>
#include <math.h>

/* how obs scene! */

struct obs_scene_item {
	volatile long ref;
	volatile bool removed;

	bool is_group;
	bool is_scene;
	bool update_transform;
	bool update_group_resize;

	int64_t id;

	struct obs_scene *parent;
	struct obs_source *source;
	volatile long active_refs;
	volatile long defer_update;
	volatile long defer_group_resize;
	volatile bool user_visible;
	volatile bool visible;
	bool selected;
	bool locked;

	gs_texrender_t *item_render;
	struct obs_sceneitem_crop crop;

	bool absolute_coordinates;
	struct vec2 pos;
	struct vec2 scale;
	struct vec2 scale_ref;
	float rot;
	uint32_t align;

	/* last width/height of the source, this is used to check whether
	 * the transform needs updating */
	uint32_t last_width;
	uint32_t last_height;

	struct vec2 output_scale;
	enum obs_scale_type scale_filter;

	enum obs_blending_method blend_method;
	enum obs_blending_type blend_type;

	struct matrix4 box_transform;
	struct vec2 box_scale;
	struct matrix4 draw_transform;

	enum obs_bounds_type bounds_type;
	uint32_t bounds_align;
	struct vec2 bounds;
	bool crop_to_bounds;
	struct obs_sceneitem_crop bounds_crop;

	obs_hotkey_pair_id toggle_visibility;

	obs_data_t *private_settings;

	pthread_mutex_t actions_mutex;
	obs_scene_item_action_array_t audio_actions;

	struct obs_source *show_transition;
	struct obs_source *hide_transition;
	uint32_t show_transition_duration;
	uint32_t hide_transition_duration;

	/* would do **prev_next, but not really great for reordering */
	struct obs_scene_item *prev;
	struct obs_scene_item *next;

	/* Appended: the Rust-owned state of removed, active_refs and
	 * user_visible (#7704). The hybrid mirrors them into the fields above;
	 * the C reference and items built by hand leave it NULL. */
	void *state;
};

struct obs_scene {
	struct obs_source *source;

	bool is_group;
	/* Atomic: obs_source_get_width() and obs_source_get_height() read these
	 * with no lock, on any thread. A caller that holds a scene's audio lock
	 * must not take the video lock (full_lock() order), so the getters do
	 * not take it. cx and cy hold a uint32_t. A reader can see a new cx with
	 * an old cy for one call. */
	volatile bool custom_size;
	volatile long cx;
	volatile long cy;

	bool absolute_coordinates;
	uint32_t last_width;
	uint32_t last_height;

	int64_t id_counter;

	pthread_mutex_t video_mutex;
	pthread_mutex_t audio_mutex;
	struct obs_scene_item *first_item;

	/* Changes whenever an item leaves the list of first_item, so that
	 * obs_scene_enum_items() knows its snapshot still holds only items of
	 * this scene (#7448). Written and compared under the scene's lock.
	 * Atomic: obs_scene_reorder_items2() takes items out of a group's scene
	 * under the lock of the scene that shows the group. */
	volatile long list_generation;
};

/* Before item->parent = parent, which the paths that move items store in Rust
 * (item_link's store_parent()): the scene the item leaves, if any, gets a new
 * list generation. */
static inline void obs_scene_item_leave(struct obs_scene_item *item, struct obs_scene *parent)
{
	if (item->parent && item->parent != parent)
		os_atomic_inc_long(&item->parent->list_generation);
}

/* Scene item crop arithmetic for obs-scene.c, here so that
 * test_scene_crop_steps can build it on its own with UBSan. The size, the
 * rescale, the offset and the clamp are in obs-scene-crop.h. */

/* A crop read from a scene collection, as an int: the nearest one when it
 * is past the range. */
static inline int obs_scene_crop_from_int64(int64_t crop)
{
	if (crop > INT_MAX)
		return INT_MAX;
	if (crop < INT_MIN)
		return INT_MIN;
	return (int)crop;
}
