#include "libobs/build/libobs.pch.h"

/* duplicate_item_data(), moved verbatim out of obs-scene.c.h (#7262), kept
 * for the C reference (group libobs.ported-scenes-duplicate-item-data),
 * where obs-scenes-duplicate-item-data-entry.c.h gives it the
 * obs_scene_item_data_copy_run() symbol. The hybrid runs the Rust port
 * (obs-scene::duplicate_item_data) over
 * obs-scenes-duplicate-item-data-fields.c.h, whose static wrapper keeps the
 * name for the scene duplicate and ungroup adapters. */

static inline void duplicate_item_data(struct obs_scene_item *dst, struct obs_scene_item *src,
				       bool defer_texture_update, bool duplicate_hotkeys)
{
	struct obs_scene *dst_scene = dst->parent;

	if (!os_atomic_load_bool(&src->user_visible))
		obs_sceneitem_set_visibility(dst, false);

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

	if (src->show_transition) {
		obs_source_t *transition =
			obs_source_duplicate(src->show_transition, obs_source_get_name(src->show_transition), true);
		obs_sceneitem_set_transition(dst, true, transition);
		obs_source_release(transition);
	}
	if (src->hide_transition) {
		obs_source_t *transition =
			obs_source_duplicate(src->hide_transition, obs_source_get_name(src->hide_transition), true);
		obs_sceneitem_set_transition(dst, false, transition);
		obs_source_release(transition);
	}
	dst->show_transition_duration = src->show_transition_duration;
	dst->hide_transition_duration = src->hide_transition_duration;

	if (duplicate_hotkeys && !dst_scene->source->context.private) {
		struct dstr show = {0};
		struct dstr hide = {0};
		obs_data_array_t *data0 = NULL;
		obs_data_array_t *data1 = NULL;

		obs_hotkey_pair_save(src->toggle_visibility, &data0, &data1);
		obs_hotkey_pair_load(dst->toggle_visibility, data0, data1);

		/* Fix scene item ID */
		dstr_printf(&show, "libobs.show_scene_item.%" PRIi64, dst->id);
		dstr_printf(&hide, "libobs.hide_scene_item.%" PRIi64, dst->id);
		obs_hotkey_pair_set_names(dst->toggle_visibility, show.array, hide.array);

		obs_data_array_release(data0);
		obs_data_array_release(data1);
		dstr_free(&show);
		dstr_free(&hide);
	}

	obs_sceneitem_set_crop(dst, &src->crop);
	obs_sceneitem_set_locked(dst, src->locked);

	if (defer_texture_update) {
		os_atomic_set_bool(&dst->update_transform, true);
	}

	obs_data_apply(dst->private_settings, src->private_settings);
}
