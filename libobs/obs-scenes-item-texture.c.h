#include "libobs/build/libobs.pch.h"

/* render_item_texture() with render_effect() and render_technique_name(),
 * the two lookups only it uses, moved verbatim out of obs-scene.c.h, kept
 * for the C reference (group libobs.ported-scenes-item-texture), where
 * obs_scene_item_texture_run() in obs-scenes-item-texture-entry.c.h calls
 * it. The hybrid runs the Rust port (obs-scene::scene_item_texture, #7308)
 * over obs-scenes-item-texture-fields.c.h. */

static gs_effect_t *render_effect(int effect)
{
	switch (effect) {
	case OBS_SCENE_RENDER_EFFECT_BILINEAR_LOWRES:
		return obs->video.bilinear_lowres_effect;
	case OBS_SCENE_RENDER_EFFECT_BICUBIC:
		return obs->video.bicubic_effect;
	case OBS_SCENE_RENDER_EFFECT_LANCZOS:
		return obs->video.lanczos_effect;
	case OBS_SCENE_RENDER_EFFECT_AREA:
		return obs->video.area_effect;
	}
	return obs->video.default_effect;
}

static const char *render_technique_name(enum obs_scene_render_technique_id tech)
{
	switch (tech) {
	case OBS_SCENE_RENDER_TECH_DRAW:
		return "Draw";
	case OBS_SCENE_RENDER_TECH_DRAW_MULTIPLY:
		return "DrawMultiply";
	case OBS_SCENE_RENDER_TECH_DRAW_TONEMAP:
		return "DrawTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_MULTIPLY_TONEMAP:
		return "DrawMultiplyTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE:
		return "DrawUpscale";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_MULTIPLY:
		return "DrawUpscaleMultiply";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_TONEMAP:
		return "DrawUpscaleTonemap";
	case OBS_SCENE_RENDER_TECH_DRAW_UPSCALE_MULTIPLY_TONEMAP:
		return "DrawUpscaleMultiplyTonemap";
	}
	return "Draw";
}

static void render_item_texture(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	gs_texture_t *tex = gs_texrender_get_texture(item->item_render);
	if (!tex) {
		return;
	}

	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE, "render_item_texture");

	uint32_t cx = gs_texture_get_width(tex);
	uint32_t cy = gs_texture_get_height(tex);

	gs_effect_t *effect = render_effect(plan->effect.effect);

	if (plan->effect.point_sampler) {
		gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
		gs_effect_set_next_sampler(image, obs->video.point_sampler);
	}

	if (plan->effect.base_dimension) {
		gs_eparam_t *const scale_param = gs_effect_get_param_by_name(effect, "base_dimension");
		if (scale_param) {
			struct vec2 base_res = {(float)cx, (float)cy};

			gs_effect_set_vec2(scale_param, &base_res);
		}

		gs_eparam_t *const scale_i_param = gs_effect_get_param_by_name(effect, "base_dimension_i");
		if (scale_i_param) {
			struct vec2 base_res_i = {1.0f / (float)cx, 1.0f / (float)cy};

			gs_effect_set_vec2(scale_i_param, &base_res_i);
		}
	}

	const char *tech_name = render_technique_name((enum obs_scene_render_technique_id)plan->technique);

	gs_eparam_t *const multiplier_param = gs_effect_get_param_by_name(effect, "multiplier");
	if (multiplier_param)
		gs_effect_set_float(multiplier_param, plan->multiplier);

	gs_blend_state_push();

	/* The row: obs_scene_render_blend_row(), Normal for a mode outside the
	 * table (#6770). */
	const struct obs_blend_mode_param *blend = &obs_blend_mode_params[plan->blend_row];
	gs_blend_function_separate(blend->src_color, blend->dst_color, blend->src_alpha, blend->dst_alpha);
	gs_blend_op(blend->op);

	while (gs_effect_loop(effect, tech_name))
		obs_source_draw(tex, 0, 0, 0, 0, 0);

	gs_blend_state_pop();

	GS_DEBUG_MARKER_END();
}
