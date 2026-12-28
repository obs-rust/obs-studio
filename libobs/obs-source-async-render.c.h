#include "libobs/build/libobs.pch.h"

/* obs_source_render_async_video() (no EXPORT; source_render_video() and
 * obs_source_skip_video_filter() run it to draw the frame of an async
 * source) and its two steps, rotate_async_video() and
 * obs_source_draw_texture(), moved verbatim out of obs-source.c.h (#5941).
 * The draw decisions are in obs-source-draw-plan.c; this keeps the source's
 * fields, the profiler bracket and the graphics calls. */

static inline void obs_source_draw_texture(struct obs_source *source, gs_effect_t *effect)
{
	gs_texture_t *tex = source->async_textures[0];
	gs_eparam_t *param;

	if (source->async_texrender)
		tex = gs_texrender_get_texture(source->async_texrender);

	if (!tex)
		return;

	param = gs_effect_get_param_by_name(effect, "image");

	const bool linear_srgb = gs_get_linear_srgb();

	const bool previous = gs_framebuffer_srgb_enabled();
	gs_enable_framebuffer_srgb(linear_srgb);

	if (linear_srgb) {
		gs_effect_set_texture_srgb(param, tex);
	} else {
		gs_effect_set_texture(param, tex);
	}

	gs_draw_sprite(tex, source->async_flip ? GS_FLIP_V : 0, 0, 0);

	gs_enable_framebuffer_srgb(previous);
}

static void rotate_async_video(obs_source_t *source, long rotation)
{
	const float x = obs_source_draw_plan_rotation_x(rotation, source->async_width, source->async_height);
	const float y = obs_source_draw_plan_rotation_y(rotation, source->async_width, source->async_height);

	gs_matrix_translate3f(x, y, 0);
	gs_matrix_rotaa4f(0.0f, 0.0f, -1.0f, RAD((float)rotation));
}

void obs_source_render_async_video(obs_source_t *source);
void obs_source_render_async_video(obs_source_t *source)
{
	if (source->async_textures[0] && os_atomic_load_bool(&source->async_active) &&
	    !os_atomic_load_bool(&source->async_textures_stale)) {
		gs_timer_t *timer = NULL;
		const uint64_t start = source_profiler_source_render_begin(&timer);

		const enum gs_color_space source_space = convert_video_space(source->async_format, source->async_trc);

		gs_effect_t *const effect = obs_get_base_effect(OBS_EFFECT_DEFAULT);
		const enum gs_color_space current_space = gs_get_color_space();
		const bool linear_srgb = obs_source_draw_plan_async_linear_srgb((int)source_space, (int)current_space,
										gs_get_linear_srgb());
		const bool nonlinear_alpha = obs_source_draw_plan_async_nonlinear_alpha((int)source_space, linear_srgb,
											source->async_linear_alpha);
		const char *tech_name = obs_source_draw_technique_name(
			obs_source_draw_plan_technique((int)source_space, (int)current_space, nonlinear_alpha));
		const float multiplier = obs_source_draw_plan_reads_white_level((int)source_space, (int)current_space)
						 ? obs_source_draw_plan_multiplier((int)source_space,
										   (int)current_space,
										   obs_get_video_sdr_white_level())
						 : 1.0f;

		const bool previous = gs_set_linear_srgb(linear_srgb);

		gs_technique_t *const tech = gs_effect_get_technique(effect, tech_name);
		gs_effect_set_float(gs_effect_get_param_by_name(effect, "multiplier"), multiplier);
		gs_technique_begin(tech);
		gs_technique_begin_pass(tech, 0);

		long rotation = os_atomic_load_long(&source->async_rotation);
		if (rotation) {
			gs_matrix_push();
			rotate_async_video(source, rotation);
		}

		if (nonlinear_alpha) {
			gs_blend_state_push();
			gs_blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
		}

		obs_source_draw_texture(source, effect);

		if (nonlinear_alpha) {
			gs_blend_state_pop();
		}

		if (rotation) {
			gs_matrix_pop();
		}

		gs_technique_end_pass(tech);
		gs_technique_end(tech);

		gs_set_linear_srgb(previous);

		source_profiler_source_render_end(source, start, timer);
	}
}
