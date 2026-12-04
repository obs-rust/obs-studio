#include "libobs/build/libobs.pch.h"

/* source_render(), the draw behind obs_source_default_render() and
 * obs_source_main_render(): the source's own video_render, drawn straight or,
 * when its colour space differs from the target's, through
 * color_space_texrender and the default effect. Moved verbatim out of
 * obs-source.c.h with its hidden wrapper
 * obs_source_default_render_source_render() (no EXPORT) (#5976). Every
 * decision is in obs-source-draw-plan.c; this keeps the profiler bracket, the
 * source's fields, the texrender cache and the graphics calls. */

static void source_render(obs_source_t *source, gs_effect_t *effect)
{
	gs_timer_t *timer = NULL;
	const uint64_t start = source_profiler_source_render_begin(&timer);

	void *const data = source->context.data;
	const enum gs_color_space current_space = gs_get_color_space();
	const enum gs_color_space source_space = obs_source_get_color_space(source, 1, &current_space);

	enum gs_color_format format = gs_get_format_from_space(source_space);
	const bool convert = obs_source_draw_plan_convert((int)source_space, (int)current_space);
	const char *convert_tech = obs_source_draw_technique_name(
		obs_source_draw_plan_technique((int)source_space, (int)current_space, false));
	const float multiplier = obs_source_draw_plan_reads_white_level((int)source_space, (int)current_space)
					 ? obs_source_draw_plan_multiplier((int)source_space, (int)current_space,
									   obs_get_video_sdr_white_level())
					 : 1.0f;

	if (convert) {
		if (source->color_space_texrender) {
			if (gs_texrender_get_format(source->color_space_texrender) != format) {
				gs_texrender_destroy(source->color_space_texrender);
				source->color_space_texrender = NULL;
			}
		}

		if (!source->color_space_texrender) {
			source->color_space_texrender = gs_texrender_create(format, GS_ZS_NONE);
		}

		gs_texrender_reset(source->color_space_texrender);
		const uint32_t cx = obs_source_base_width(source);
		const uint32_t cy = obs_source_base_height(source);
		if (gs_texrender_begin_with_color_space(source->color_space_texrender, cx, cy, source_space)) {
			gs_enable_blending(false);

			struct vec4 clear_color;
			vec4_zero(&clear_color);
			gs_clear(GS_CLEAR_COLOR, &clear_color, 0.0f, 0);
			gs_ortho(0.0f, (float)cx, 0.0f, (float)cy, -100.0f, 100.0f);

			obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
			source->info.video_render(data, effect);
			obs_gpu_owner_pop(gpu_previous);

			gs_enable_blending(true);

			gs_texrender_end(source->color_space_texrender);

			gs_effect_t *default_effect = obs->video.default_effect;
			gs_technique_t *tech = gs_effect_get_technique(default_effect, convert_tech);

			const bool previous = gs_framebuffer_srgb_enabled();
			gs_enable_framebuffer_srgb(true);

			gs_texture_t *const tex = gs_texrender_get_texture(source->color_space_texrender);
			gs_effect_set_texture_srgb(gs_effect_get_param_by_name(default_effect, "image"), tex);
			gs_effect_set_float(gs_effect_get_param_by_name(default_effect, "multiplier"), multiplier);

			gs_blend_state_push();
			gs_blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);

			const size_t passes = gs_technique_begin(tech);
			for (size_t i = 0; i < passes; i++) {
				gs_technique_begin_pass(tech, i);
				gs_draw_sprite(tex, 0, 0, 0);
				gs_technique_end_pass(tech);
			}
			gs_technique_end(tech);

			gs_blend_state_pop();

			gs_enable_framebuffer_srgb(previous);
		}
	} else {
		obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
		source->info.video_render(data, effect);
		obs_gpu_owner_pop(gpu_previous);
	}
	source_profiler_source_render_end(source, start, timer);
}

/* The static draw obs_source_default_render() makes
 * (obs-source-default-render.c.h, and its fields adapter
 * obs-source-default-render-fields.c.h for the Rust port). Hidden: no
 * EXPORT. */
void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect);
void obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect)
{
	source_render(source, effect);
}
