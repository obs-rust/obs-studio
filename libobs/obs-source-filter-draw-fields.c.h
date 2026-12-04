#include "libobs/build/libobs.pch.h"

/* What render_filter_bypass() and render_filter_tex() call (the obs-source
 * shim of obs_source_process_filter_end_render_bypass() and _tex()), each
 * one call of the original: the technique and "image" lookups, linear and
 * framebuffer sRGB, the texture setters, the technique and pass begins and
 * ends, the target's render and the sprite. Rust decides which run, in what
 * order and with which arguments. */

gs_technique_t *obs_source_filter_draw_technique(gs_effect_t *effect, const char *tech_name);
gs_technique_t *obs_source_filter_draw_technique(gs_effect_t *effect, const char *tech_name)
{
	return gs_effect_get_technique(effect, tech_name);
}

gs_eparam_t *obs_source_filter_draw_image_param(gs_effect_t *effect);
gs_eparam_t *obs_source_filter_draw_image_param(gs_effect_t *effect)
{
	return gs_effect_get_param_by_name(effect, "image");
}

bool obs_source_filter_draw_linear_srgb(void);
bool obs_source_filter_draw_linear_srgb(void)
{
	return gs_get_linear_srgb();
}

bool obs_source_filter_draw_framebuffer_srgb_enabled(void);
bool obs_source_filter_draw_framebuffer_srgb_enabled(void)
{
	return gs_framebuffer_srgb_enabled();
}

void obs_source_filter_draw_enable_framebuffer_srgb(bool enable);
void obs_source_filter_draw_enable_framebuffer_srgb(bool enable)
{
	gs_enable_framebuffer_srgb(enable);
}

void obs_source_filter_draw_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_filter_draw_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture_srgb(param, tex);
}

void obs_source_filter_draw_set_texture(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_filter_draw_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture(param, tex);
}

size_t obs_source_filter_draw_begin(gs_technique_t *tech);
size_t obs_source_filter_draw_begin(gs_technique_t *tech)
{
	return gs_technique_begin(tech);
}

void obs_source_filter_draw_begin_pass(gs_technique_t *tech, size_t pass);
void obs_source_filter_draw_begin_pass(gs_technique_t *tech, size_t pass)
{
	gs_technique_begin_pass(tech, pass);
}

void obs_source_filter_draw_video_render(obs_source_t *target);
void obs_source_filter_draw_video_render(obs_source_t *target)
{
	obs_source_video_render(target);
}

void obs_source_filter_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height);
void obs_source_filter_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	gs_draw_sprite(tex, flip, width, height);
}

void obs_source_filter_draw_end_pass(gs_technique_t *tech);
void obs_source_filter_draw_end_pass(gs_technique_t *tech)
{
	gs_technique_end_pass(tech);
}

void obs_source_filter_draw_end(gs_technique_t *tech);
void obs_source_filter_draw_end(gs_technique_t *tech)
{
	gs_technique_end(tech);
}
