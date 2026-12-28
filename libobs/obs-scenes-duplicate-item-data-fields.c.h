#include "libobs/build/libobs.pch.h"

/* The fields and calls of duplicate_item_data() (#7262), which the Rust
 * obs_scene_item_data_copy_run() decides over; C keeps the items' fields,
 * obs_sceneitem_set_visibility(), the transition duplicate and setter, the
 * hotkey pair save, load and rename, the crop and lock setters and
 * obs_data_apply(), so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * The static stays here for obs-scene-duplicate-fields.c.h and
 * obs-sceneitem-group-ungroup-fields.c.h, which declare it. The C
 * reference's obs-scenes-duplicate-item-data-entry.c.h gives the original
 * the same symbol.
 *
 * obs_scene_item_data_transition() gives a reference, read under the
 * parent's video lock that obs_sceneitem_set_transition() swaps it under:
 * obs_scene_duplicate() copies outside the source scene's lock, so another
 * thread can replace the transition and release its last reference during
 * the duplicate (#7783). The core releases it. The original reads it with no
 * lock and no reference. */
obs_scene_t *obs_sceneitem_fields_lock(const obs_sceneitem_t *item);
void obs_sceneitem_fields_unlock(obs_scene_t *scene);
void obs_scene_item_data_copy_run(struct obs_scene_item *dst, struct obs_scene_item *src, bool defer_texture_update,
				  bool duplicate_hotkeys);

obs_scene_t *obs_scene_item_data_parent(struct obs_scene_item *item);
bool obs_scene_item_data_user_visible(struct obs_scene_item *item);
void obs_scene_item_data_hide(struct obs_scene_item *item);
void obs_scene_item_data_copy_fields(struct obs_scene_item *dst, struct obs_scene_item *src);
obs_source_t *obs_scene_item_data_transition(struct obs_scene_item *item, bool show);
obs_source_t *obs_scene_item_data_duplicate_transition(obs_source_t *transition);
void obs_scene_item_data_set_transition(struct obs_scene_item *item, bool show, obs_source_t *transition);
void obs_scene_item_data_release_transition(obs_source_t *transition);
void obs_scene_item_data_copy_durations(struct obs_scene_item *dst, struct obs_scene_item *src);
bool obs_scene_item_data_scene_private(obs_scene_t *scene);
void obs_scene_item_data_save_hotkeys(struct obs_scene_item *src, obs_data_array_t **data0, obs_data_array_t **data1);
void obs_scene_item_data_load_hotkeys(struct obs_scene_item *dst, obs_data_array_t *data0, obs_data_array_t *data1);
int64_t obs_scene_item_data_id(struct obs_scene_item *item);
void obs_scene_item_data_set_hotkey_names(struct obs_scene_item *dst, const char *show, const char *hide);
void obs_scene_item_data_release_array(obs_data_array_t *array);
void obs_scene_item_data_copy_crop(struct obs_scene_item *dst, struct obs_scene_item *src);
void obs_scene_item_data_copy_locked(struct obs_scene_item *dst, struct obs_scene_item *src);
void obs_scene_item_data_defer_update(struct obs_scene_item *item);
void obs_scene_item_data_apply_private_settings(struct obs_scene_item *dst, struct obs_scene_item *src);

static inline void duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src,
				       bool defer_texture_update, bool duplicate_hotkeys)
{
	obs_scene_item_data_copy_run(dst, src, defer_texture_update, duplicate_hotkeys);
}

obs_scene_t *obs_scene_item_data_parent(struct obs_scene_item *item)
{
	return item->parent;
}

bool obs_scene_item_data_user_visible(struct obs_scene_item *item)
{
	return os_atomic_load_bool(&item->user_visible);
}

void obs_scene_item_data_hide(struct obs_scene_item *item)
{
	obs_sceneitem_set_visibility(item, false);
}

void obs_scene_item_data_copy_fields(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	dst->selected = src->selected;
	dst->pos = src->pos;
	dst->rot = src->rot;
	dst->scale = src->scale;
	/* The scale is relative to the canvas size it was set at. */
	dst->scale_ref = src->scale_ref;
	dst->align = src->align;
	dst->last_width = src->last_width;
	dst->last_height = src->last_height;
	dst->output_scale = src->output_scale;
	dst->scale_filter = src->scale_filter;
	dst->blend_method = src->blend_method;
	dst->blend_type = src->blend_type;
	dst->box_transform = src->box_transform;
	dst->box_scale = src->box_scale;
	dst->draw_transform = src->draw_transform;
	dst->bounds_type = src->bounds_type;
	dst->bounds_align = src->bounds_align;
	dst->bounds = src->bounds;
	dst->crop_to_bounds = src->crop_to_bounds;
	dst->bounds_crop = src->bounds_crop;
}

obs_source_t *obs_scene_item_data_transition(struct obs_scene_item *item, bool show)
{
	obs_scene_t *scene = obs_sceneitem_fields_lock(item);
	obs_source_t *transition = obs_source_get_ref(show ? item->show_transition : item->hide_transition);
	obs_sceneitem_fields_unlock(scene);
	return transition;
}

obs_source_t *obs_scene_item_data_duplicate_transition(obs_source_t *transition)
{
	return obs_source_duplicate(transition, obs_source_get_name(transition), true);
}

void obs_scene_item_data_set_transition(struct obs_scene_item *item, bool show, obs_source_t *transition)
{
	obs_sceneitem_set_transition(item, show, transition);
}

void obs_scene_item_data_release_transition(obs_source_t *transition)
{
	obs_source_release(transition);
}

void obs_scene_item_data_copy_durations(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	dst->show_transition_duration = src->show_transition_duration;
	dst->hide_transition_duration = src->hide_transition_duration;
}

bool obs_scene_item_data_scene_private(obs_scene_t *scene)
{
	return scene->source->context.private;
}

void obs_scene_item_data_save_hotkeys(struct obs_scene_item *src, obs_data_array_t **data0, obs_data_array_t **data1)
{
	obs_hotkey_pair_save(src->toggle_visibility, data0, data1);
}

void obs_scene_item_data_load_hotkeys(struct obs_scene_item *dst, obs_data_array_t *data0, obs_data_array_t *data1)
{
	obs_hotkey_pair_load(dst->toggle_visibility, data0, data1);
}

int64_t obs_scene_item_data_id(struct obs_scene_item *item)
{
	return item->id;
}

void obs_scene_item_data_set_hotkey_names(struct obs_scene_item *dst, const char *show, const char *hide)
{
	obs_hotkey_pair_set_names(dst->toggle_visibility, show, hide);
}

void obs_scene_item_data_release_array(obs_data_array_t *array)
{
	obs_data_array_release(array);
}

void obs_scene_item_data_copy_crop(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	obs_sceneitem_set_crop(dst, &src->crop);
}

void obs_scene_item_data_copy_locked(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	obs_sceneitem_set_locked(dst, src->locked);
}

void obs_scene_item_data_defer_update(struct obs_scene_item *item)
{
	os_atomic_set_bool(&item->update_transform, true);
}

void obs_scene_item_data_apply_private_settings(struct obs_scene_item *dst, struct obs_scene_item *src)
{
	obs_data_apply(dst->private_settings, src->private_settings);
}
