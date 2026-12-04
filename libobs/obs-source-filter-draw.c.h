#include "libobs/build/libobs.pch.h"

static inline void render_filter_bypass(obs_source_t *target, gs_effect_t *effect, const char *tech_name)
{
	gs_technique_t *tech = gs_effect_get_technique(effect, tech_name);
	size_t passes, i;

	passes = gs_technique_begin(tech);
	for (i = 0; i < passes; i++) {
		gs_technique_begin_pass(tech, i);
		obs_source_video_render(target);
		gs_technique_end_pass(tech);
	}
	gs_technique_end(tech);
}

static inline void render_filter_tex(gs_texture_t *tex, gs_effect_t *effect, uint32_t width, uint32_t height,
				     const char *tech_name)
{
	gs_technique_t *tech = gs_effect_get_technique(effect, tech_name);
	gs_eparam_t *image = gs_effect_get_param_by_name(effect, "image");
	size_t passes, i;

	const bool linear_srgb = gs_get_linear_srgb();

	const bool previous = gs_framebuffer_srgb_enabled();
	gs_enable_framebuffer_srgb(linear_srgb);

	if (linear_srgb)
		gs_effect_set_texture_srgb(image, tex);
	else
		gs_effect_set_texture(image, tex);

	passes = gs_technique_begin(tech);
	for (i = 0; i < passes; i++) {
		gs_technique_begin_pass(tech, i);
		gs_draw_sprite(tex, 0, width, height);
		gs_technique_end_pass(tech);
	}
	gs_technique_end(tech);

	gs_enable_framebuffer_srgb(previous);
}

/* The static draws obs_source_process_filter_tech_end() makes
 * (obs-source-process-filter-end.c.h). Hidden: no EXPORT. */
void obs_source_process_filter_end_render_bypass(obs_source_t *target, gs_effect_t *effect, const char *tech_name);
void obs_source_process_filter_end_render_bypass(obs_source_t *target, gs_effect_t *effect, const char *tech_name)
{
	render_filter_bypass(target, effect, tech_name);
}

void obs_source_process_filter_end_render_tex(gs_texture_t *tex, gs_effect_t *effect, uint32_t width, uint32_t height,
					      const char *tech_name);
void obs_source_process_filter_end_render_tex(gs_texture_t *tex, gs_effect_t *effect, uint32_t width, uint32_t height,
					      const char *tech_name)
{
	render_filter_tex(tex, effect, width, height, tech_name);
}
