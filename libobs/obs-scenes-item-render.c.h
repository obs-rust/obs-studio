#include "libobs/build/libobs.pch.h"

/* render_item() with render_empty_item_transition(), the one helper only it
 * uses, moved verbatim out of obs-scene.c.h, kept for the C reference (group
 * libobs.ported-scenes-item-render), where obs_scene_item_render_run() in
 * obs-scenes-item-render-entry.c.h calls it and forwards
 * scene_transition_active() and render_item_texture(). The hybrid runs the
 * Rust port (obs-scene::scene_item_render, #7313) over
 * obs-scenes-item-render-fields.c.h. */

/* An item's show/hide transition only runs out, and releases the item's
 * source, when it is rendered. An item drawn through a texture is skipped
 * while its source has no size (a Media Source that cleared its frame at the
 * end), so render the running transition anyway: with no size it draws
 * nothing, as for an item drawn directly. */
static void render_empty_item_transition(struct obs_scene_item *item, enum obs_scene_render_child_id child)
{
	obs_source_t *transition = NULL;

	switch (child) {
	case OBS_SCENE_RENDER_CHILD_SHOW:
		transition = item->show_transition;
		break;
	case OBS_SCENE_RENDER_CHILD_HIDE:
		transition = item->hide_transition;
		break;
	case OBS_SCENE_RENDER_CHILD_SOURCE:
		break;
	}

	if (!transition)
		return;

	obs_transition_set_size(transition, 0, 0);
	obs_source_video_render(transition);
}

static inline void render_item(struct obs_scene_item *item)
{
	GS_DEBUG_MARKER_BEGIN_FORMAT(GS_DEBUG_COLOR_ITEM, "Item: %s", obs_source_get_name(item->source));

	obs_source_t *const source = item->source;
	const enum gs_color_space current_space = gs_get_color_space();
	const enum gs_color_space source_space = obs_source_get_color_space(source, 1, &current_space);
	const enum gs_color_format format = gs_get_format_from_space(source_space);

	const bool has_texrender = item->item_render != NULL;
	const bool format_matches = has_texrender && (gs_texrender_get_format(item->item_render) == format);
	const bool user_visible = os_atomic_load_bool(&item->user_visible);
	const bool show_active = user_visible && scene_transition_active(item->show_transition);
	const bool hide_active = !user_visible && scene_transition_active(item->hide_transition);

	const struct obs_scene_render_item_input input = {
		.triggers =
			{
				.crop_left = item->crop.left,
				.crop_top = item->crop.top,
				.crop_right = item->crop.right,
				.crop_bottom = item->crop.bottom,
				.bounds_crop_left = item->bounds_crop.left,
				.bounds_crop_top = item->bounds_crop.top,
				.bounds_crop_right = item->bounds_crop.right,
				.bounds_crop_bottom = item->bounds_crop.bottom,
				.scale_filter = (int)item->scale_filter,
				.blend_method = (int)item->blend_method,
				.blend_type = (int)item->blend_type,
				.is_scene = source && source->info.type == OBS_SOURCE_TYPE_SCENE,
				.is_group = item->is_group,
			},
		.scale_x = item->output_scale.x,
		.scale_y = item->output_scale.y,
		.sdr_white_level = (obs && obs->video.graphics) ? obs->video.sdr_white_level : 300.f,
		.current_space = (int)current_space,
		.source_space = (int)source_space,
		.has_texrender = has_texrender,
		.format_matches = format_matches,
		.user_visible = user_visible,
		.show_active = show_active,
		.hide_active = hide_active,
	};
	struct obs_scene_render_item_plan plan;
	obs_scene_render_item_plan(&input, &item->draw_transform, &plan);

	const enum obs_scene_render_texrender action = (enum obs_scene_render_texrender)plan.texrender_action;
	const enum obs_scene_render_child_id child = (enum obs_scene_render_child_id)plan.child;

	if (action == OBS_SCENE_RENDER_TEXRENDER_DESTROY || action == OBS_SCENE_RENDER_TEXRENDER_RECREATE) {
		gs_texrender_destroy(item->item_render);
		item->item_render = NULL;
	}

	if (action == OBS_SCENE_RENDER_TEXRENDER_CREATE || action == OBS_SCENE_RENDER_TEXRENDER_RECREATE) {
		item->item_render = gs_texrender_create(format, GS_ZS_NONE);
	}

	if (item->item_render) {
		uint32_t width = obs_source_get_width(item->source);
		uint32_t height = obs_source_get_height(item->source);
		struct obs_scene_render_size_plan size_plan;
		obs_scene_render_texrender_size(&input.triggers, width, height, &size_plan);

		if (size_plan.size_empty) {
			render_empty_item_transition(item, child);
			goto cleanup;
		}

		uint32_t cx = size_plan.cx;
		uint32_t cy = size_plan.cy;

		if (cx && cy && gs_texrender_begin_with_color_space(item->item_render, cx, cy, source_space)) {
			float cx_scale = (float)width / (float)cx;
			float cy_scale = (float)height / (float)cy;
			struct vec4 clear_color;

			/* White for Darken (#1406), see
			 * obs_scene_render_clear_white(). */
			if (plan.clear_white)
				vec4_set(&clear_color, 1.0f, 1.0f, 1.0f, 1.0f);
			else
				vec4_zero(&clear_color);
			gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
			gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);

			gs_matrix_scale3f(cx_scale, cy_scale, 1.0f);
			gs_matrix_translate3f(-plan.crop_offset_x, -plan.crop_offset_y, 0.0f);

			switch (child) {
			case OBS_SCENE_RENDER_CHILD_SHOW: {
				const uint32_t show_cx = obs_source_get_width(item->source);
				const uint32_t show_cy = obs_source_get_height(item->source);
				obs_transition_set_size(item->show_transition, show_cx, show_cy);
				obs_source_video_render(item->show_transition);
				break;
			}
			case OBS_SCENE_RENDER_CHILD_HIDE: {
				const uint32_t hide_cx = obs_source_get_width(item->source);
				const uint32_t hide_cy = obs_source_get_height(item->source);
				obs_transition_set_size(item->hide_transition, hide_cx, hide_cy);
				obs_source_video_render(item->hide_transition);
				break;
			}
			case OBS_SCENE_RENDER_CHILD_SOURCE:
				obs_source_set_texcoords_centered(item->source, true);
				obs_source_video_render(item->source);
				obs_source_set_texcoords_centered(item->source, false);
				break;
			}

			gs_texrender_end(item->item_render);
		}
	}

	const bool linear_srgb = item->item_render ? plan.linear_srgb : true;
	const bool previous = gs_set_linear_srgb(linear_srgb);
	gs_matrix_push();
	gs_matrix_mul(&item->draw_transform);
	if (item->item_render) {
		render_item_texture(item, &plan);
	} else {
		switch (child) {
		case OBS_SCENE_RENDER_CHILD_SHOW: {
			const uint32_t cx = obs_source_get_width(item->source);
			const uint32_t cy = obs_source_get_height(item->source);
			obs_transition_set_size(item->show_transition, cx, cy);
			obs_source_video_render(item->show_transition);
			break;
		}
		case OBS_SCENE_RENDER_CHILD_HIDE: {
			const uint32_t cx = obs_source_get_width(item->source);
			const uint32_t cy = obs_source_get_height(item->source);
			obs_transition_set_size(item->hide_transition, cx, cy);
			obs_source_video_render(item->hide_transition);
			break;
		}
		case OBS_SCENE_RENDER_CHILD_SOURCE: {
			const bool centered = plan.use_texrender ? obs_scene_texcoords_centered(&item->draw_transform)
								 : plan.texcoords_centered;
			obs_source_set_texcoords_centered(item->source, centered);
			obs_source_video_render(item->source);
			obs_source_set_texcoords_centered(item->source, false);
			break;
		}
		}
	}
	gs_matrix_pop();
	gs_set_linear_srgb(previous);

cleanup:
	GS_DEBUG_MARKER_END();
}
