#include "libobs/build/libobs.pch.h"

/* The item's texrender, obs->video and the graphics calls of
 * render_item_texture() (#7308), which the Rust obs_scene_item_texture_run()
 * runs in the original's order; C keeps the item's layout, the texrender,
 * obs->video's effects and point sampler, the blend table read
 * (obs_blend_mode_params[row], unchecked as in the original) and every gs_*
 * call, so no layout is mirrored. Hidden in libobs: not EXPORT.
 *
 * render_item_texture() stays static here for render_item() in
 * obs-scene.c.h, earlier in this group, which declares it; it passes the
 * plan's fields the draw reads as values. */
void obs_scene_item_texture_run(obs_sceneitem_t *item, int effect, bool point_sampler, bool base_dimension,
				int technique, float multiplier, int blend_row);

gs_texture_t *obs_scene_item_texture_get(obs_sceneitem_t *item);
void obs_scene_item_texture_marker_begin(void);
void obs_scene_item_texture_marker_end(void);
uint32_t obs_scene_item_texture_width(gs_texture_t *tex);
uint32_t obs_scene_item_texture_height(gs_texture_t *tex);
gs_effect_t *obs_scene_item_texture_effect(int slot);
gs_eparam_t *obs_scene_item_texture_param(gs_effect_t *effect, const char *name);
void obs_scene_item_texture_point_sampler(gs_eparam_t *image);
void obs_scene_item_texture_set_vec2(gs_eparam_t *param, float x, float y);
void obs_scene_item_texture_set_float(gs_eparam_t *param, float value);
void obs_scene_item_texture_blend_push(void);
void obs_scene_item_texture_blend_row(int row, int *src_color, int *dst_color, int *src_alpha, int *dst_alpha, int *op);
void obs_scene_item_texture_blend_function(int src_color, int dst_color, int src_alpha, int dst_alpha);
void obs_scene_item_texture_blend_op(int op);
bool obs_scene_item_texture_loop(gs_effect_t *effect, const char *technique);
void obs_scene_item_texture_draw(gs_texture_t *tex);
void obs_scene_item_texture_blend_pop(void);

static inline void render_item_texture(struct obs_scene_item *item, const struct obs_scene_render_item_plan *plan)
{
	obs_scene_item_texture_run(item, plan->effect.effect, plan->effect.point_sampler, plan->effect.base_dimension,
				   plan->technique, plan->multiplier, plan->blend_row);
}

gs_texture_t *obs_scene_item_texture_get(obs_sceneitem_t *item)
{
	return gs_texrender_get_texture(item->item_render);
}

void obs_scene_item_texture_marker_begin(void)
{
	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_ITEM_TEXTURE, "render_item_texture");
}

void obs_scene_item_texture_marker_end(void)
{
	GS_DEBUG_MARKER_END();
}

uint32_t obs_scene_item_texture_width(gs_texture_t *tex)
{
	return gs_texture_get_width(tex);
}

uint32_t obs_scene_item_texture_height(gs_texture_t *tex)
{
	return gs_texture_get_height(tex);
}

/* slot: an enum obs_scene_render_effect_id the Rust core picked, always in
 * the enum. */
gs_effect_t *obs_scene_item_texture_effect(int slot)
{
	switch (slot) {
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

gs_eparam_t *obs_scene_item_texture_param(gs_effect_t *effect, const char *name)
{
	return gs_effect_get_param_by_name(effect, name);
}

void obs_scene_item_texture_point_sampler(gs_eparam_t *image)
{
	gs_effect_set_next_sampler(image, obs->video.point_sampler);
}

void obs_scene_item_texture_set_vec2(gs_eparam_t *param, float x, float y)
{
	struct vec2 v;

	vec2_set(&v, x, y);
	gs_effect_set_vec2(param, &v);
}

void obs_scene_item_texture_set_float(gs_eparam_t *param, float value)
{
	gs_effect_set_float(param, value);
}

void obs_scene_item_texture_blend_push(void)
{
	gs_blend_state_push();
}

void obs_scene_item_texture_blend_row(int row, int *src_color, int *dst_color, int *src_alpha, int *dst_alpha, int *op)
{
	const struct obs_blend_mode_param *blend = &obs_blend_mode_params[row];

	*src_color = (int)blend->src_color;
	*dst_color = (int)blend->dst_color;
	*src_alpha = (int)blend->src_alpha;
	*dst_alpha = (int)blend->dst_alpha;
	*op = (int)blend->op;
}

void obs_scene_item_texture_blend_function(int src_color, int dst_color, int src_alpha, int dst_alpha)
{
	gs_blend_function_separate((enum gs_blend_type)src_color, (enum gs_blend_type)dst_color,
				   (enum gs_blend_type)src_alpha, (enum gs_blend_type)dst_alpha);
}

void obs_scene_item_texture_blend_op(int op)
{
	gs_blend_op((enum gs_blend_op_type)op);
}

bool obs_scene_item_texture_loop(gs_effect_t *effect, const char *technique)
{
	return gs_effect_loop(effect, technique);
}

void obs_scene_item_texture_draw(gs_texture_t *tex)
{
	obs_source_draw(tex, 0, 0, 0, 0, 0);
}

void obs_scene_item_texture_blend_pop(void)
{
	gs_blend_state_pop();
}
