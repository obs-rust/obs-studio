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

#include "libobs/build/libobs-ported-scene-render-plan.pch.h"

/* C reference for the batched per-item render decisions (ported to
 * rust/obs-scene render_plan). Hybrid libobs drops this unity group and links
 * the Rust shims. */

static inline uint32_t render_plan_batch_cropped_size(uint32_t size, int crop1, int crop2, int bounds_crop1,
						      int bounds_crop2)
{
	int64_t crop = (int64_t)crop1 + crop2 + bounds_crop1 + bounds_crop2;
	return (crop < 0 || crop > (int64_t)size) ? 2 : (size - (uint32_t)crop);
}

static inline float render_plan_batch_crop_offset(int crop, int bounds_crop)
{
	return (float)((int64_t)crop + bounds_crop);
}

void obs_scene_render_item_plan(const struct obs_scene_render_item_input *input, const struct matrix4 *draw_transform,
				struct obs_scene_render_item_plan *plan)
{
	if (!input || !plan)
		return;

	const bool use_texrender = obs_scene_render_texture_enabled(&input->triggers);
	const enum obs_scene_render_texrender action =
		obs_scene_render_texrender_action(input->has_texrender, use_texrender, input->format_matches);
	const enum obs_scene_render_child_id child =
		obs_scene_render_child(input->user_visible, input->show_active, input->hide_active);
	const bool linear_srgb = obs_scene_render_linear_srgb(use_texrender, input->triggers.blend_method);

	plan->use_texrender = use_texrender;
	plan->texrender_action = (int)action;
	plan->child = (int)child;
	plan->linear_srgb = linear_srgb;

	if (use_texrender) {
		obs_scene_render_effect(input->triggers.scale_filter, input->scale_x, input->scale_y, &plan->effect);
		plan->multiplier =
			obs_scene_render_multiplier(input->current_space, input->source_space, input->sdr_white_level);
		plan->technique = (int)obs_scene_render_technique(plan->effect.upscale, input->current_space,
								  input->source_space);
		plan->blend_row = obs_scene_render_blend_row(input->triggers.blend_type);
		plan->clear_white = obs_scene_render_clear_white(input->triggers.blend_type);
		plan->crop_offset_x =
			render_plan_batch_crop_offset(input->triggers.crop_left, input->triggers.bounds_crop_left);
		plan->crop_offset_y =
			render_plan_batch_crop_offset(input->triggers.crop_top, input->triggers.bounds_crop_top);
		plan->texcoords_centered = false;
	} else {
		plan->texcoords_centered = (child == OBS_SCENE_RENDER_CHILD_SOURCE && draw_transform)
						   ? obs_scene_texcoords_centered(draw_transform)
						   : false;
		plan->clear_white = false;
		plan->crop_offset_x = 0.0f;
		plan->crop_offset_y = 0.0f;
		plan->effect.effect = OBS_SCENE_RENDER_EFFECT_DEFAULT;
		plan->effect.point_sampler = false;
		plan->effect.base_dimension = false;
		plan->effect.upscale = false;
		plan->multiplier = 1.0f;
		plan->technique = (int)OBS_SCENE_RENDER_TECH_DRAW;
		plan->blend_row = OBS_SCENE_RENDER_BLEND_NORMAL;
	}
}

void obs_scene_render_texrender_size(const struct obs_scene_render_triggers *triggers, uint32_t width, uint32_t height,
				     struct obs_scene_render_size_plan *plan)
{
	if (!triggers || !plan)
		return;

	if (obs_scene_render_size_empty(width, height)) {
		plan->size_empty = true;
		plan->cx = 0;
		plan->cy = 0;
		return;
	}

	plan->size_empty = false;
	plan->cx = render_plan_batch_cropped_size(width, triggers->crop_left, triggers->crop_right,
						  triggers->bounds_crop_left, triggers->bounds_crop_right);
	plan->cy = render_plan_batch_cropped_size(height, triggers->crop_top, triggers->crop_bottom,
						  triggers->bounds_crop_top, triggers->bounds_crop_bottom);
}
