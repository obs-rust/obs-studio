#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust source_render() (its hidden wrapper
 * obs_source_default_render_source_render(), declared in obs-source.c.h, no
 * EXPORT; obs-source::ffi::source_convert_render, #5976), each one access of
 * obs-source-convert-render.c.h: the profiler's begin and end,
 * context.data, the current and the source's colour spaces, the format of a
 * space, the SDR white level, color_space_texrender (read and written) and
 * its format, destroy, create, reset, begin, end and texture, the base size,
 * blending, the clear, the ortho, the source's video_render, the default
 * effect, the technique and param lookups, the framebuffer sRGB flag, the
 * texture and float sets, the blend stack, the technique and pass calls and
 * the sprite. The caller passes a live source and runs in the graphics
 * context the render holds. */

/* The values the Rust core passes as numbers. */
_Static_assert(GS_BLEND_ONE == 1, "GS_BLEND_ONE");
_Static_assert(GS_BLEND_INVSRCALPHA == 5, "GS_BLEND_INVSRCALPHA");
_Static_assert(GS_ZS_NONE == 0, "GS_ZS_NONE");
_Static_assert(GS_CLEAR_COLOR == 1, "GS_CLEAR_COLOR");
_Static_assert(sizeof(enum gs_blend_type) == sizeof(int), "enum gs_blend_type is passed as int");
_Static_assert(sizeof(enum gs_zstencil_format) == sizeof(int), "enum gs_zstencil_format is passed as int");
_Static_assert(sizeof(enum gs_color_format) == sizeof(int), "enum gs_color_format is passed as int");
_Static_assert(sizeof(enum gs_color_space) == sizeof(int), "enum gs_color_space is passed as int");
_Static_assert(sizeof(enum obs_source_draw_technique) == sizeof(int), "the technique is passed as int");

uint64_t obs_source_convert_render_begin(gs_timer_t **timer);
uint64_t obs_source_convert_render_begin(gs_timer_t **timer)
{
	return source_profiler_source_render_begin(timer);
}

void obs_source_convert_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer);
void obs_source_convert_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	source_profiler_source_render_end(source, start, timer);
}

void *obs_source_convert_render_data(const obs_source_t *source);
void *obs_source_convert_render_data(const obs_source_t *source)
{
	return source->context.data;
}

int obs_source_convert_render_color_space(void);
int obs_source_convert_render_color_space(void)
{
	return (int)gs_get_color_space();
}

int obs_source_convert_render_source_space(obs_source_t *source, int current);
int obs_source_convert_render_source_space(obs_source_t *source, int current)
{
	const enum gs_color_space current_space = (enum gs_color_space)current;
	return (int)obs_source_get_color_space(source, 1, &current_space);
}

int obs_source_convert_render_format(int space);
int obs_source_convert_render_format(int space)
{
	return (int)gs_get_format_from_space((enum gs_color_space)space);
}

float obs_source_convert_render_sdr_white_level(void);
float obs_source_convert_render_sdr_white_level(void)
{
	return obs_get_video_sdr_white_level();
}

gs_texrender_t *obs_source_convert_render_texrender(const obs_source_t *source);
gs_texrender_t *obs_source_convert_render_texrender(const obs_source_t *source)
{
	return source->color_space_texrender;
}

void obs_source_convert_render_set_texrender(obs_source_t *source, gs_texrender_t *texrender);
void obs_source_convert_render_set_texrender(obs_source_t *source, gs_texrender_t *texrender)
{
	source->color_space_texrender = texrender;
}

int obs_source_convert_render_texrender_format(const gs_texrender_t *texrender);
int obs_source_convert_render_texrender_format(const gs_texrender_t *texrender)
{
	return (int)gs_texrender_get_format(texrender);
}

void obs_source_convert_render_texrender_destroy(gs_texrender_t *texrender);
void obs_source_convert_render_texrender_destroy(gs_texrender_t *texrender)
{
	gs_texrender_destroy(texrender);
}

gs_texrender_t *obs_source_convert_render_texrender_create(int format, int zsformat);
gs_texrender_t *obs_source_convert_render_texrender_create(int format, int zsformat)
{
	return gs_texrender_create((enum gs_color_format)format, (enum gs_zstencil_format)zsformat);
}

void obs_source_convert_render_texrender_reset(gs_texrender_t *texrender);
void obs_source_convert_render_texrender_reset(gs_texrender_t *texrender)
{
	gs_texrender_reset(texrender);
}

uint32_t obs_source_convert_render_width(obs_source_t *source);
uint32_t obs_source_convert_render_width(obs_source_t *source)
{
	return obs_source_base_width(source);
}

uint32_t obs_source_convert_render_height(obs_source_t *source);
uint32_t obs_source_convert_render_height(obs_source_t *source)
{
	return obs_source_base_height(source);
}

bool obs_source_convert_render_texrender_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy, int space);
bool obs_source_convert_render_texrender_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy, int space)
{
	return gs_texrender_begin_with_color_space(texrender, cx, cy, (enum gs_color_space)space);
}

void obs_source_convert_render_enable_blending(bool enable);
void obs_source_convert_render_enable_blending(bool enable)
{
	gs_enable_blending(enable);
}

void obs_source_convert_render_clear(uint32_t flags, const struct vec4 *color, float depth, uint8_t stencil);
void obs_source_convert_render_clear(uint32_t flags, const struct vec4 *color, float depth, uint8_t stencil)
{
	gs_clear(flags, color, depth, stencil);
}

void obs_source_convert_render_ortho(float left, float right, float top, float bottom, float znear, float zfar);
void obs_source_convert_render_ortho(float left, float right, float top, float bottom, float znear, float zfar)
{
	gs_ortho(left, right, top, bottom, znear, zfar);
}

void obs_source_convert_render_video_render(obs_source_t *source, void *data, gs_effect_t *effect);
void obs_source_convert_render_video_render(obs_source_t *source, void *data, gs_effect_t *effect)
{
	obs_source_t *gpu_previous = obs_gpu_owner_push(source); /* #6087 */
	source->info.video_render(data, effect);
	obs_gpu_owner_pop(gpu_previous);
}

void obs_source_convert_render_texrender_end(gs_texrender_t *texrender);
void obs_source_convert_render_texrender_end(gs_texrender_t *texrender)
{
	gs_texrender_end(texrender);
}

gs_effect_t *obs_source_convert_render_default_effect(void);
gs_effect_t *obs_source_convert_render_default_effect(void)
{
	return obs->video.default_effect;
}

gs_technique_t *obs_source_convert_render_technique(gs_effect_t *effect, int technique);
gs_technique_t *obs_source_convert_render_technique(gs_effect_t *effect, int technique)
{
	return gs_effect_get_technique(effect,
				       obs_source_draw_technique_name((enum obs_source_draw_technique)technique));
}

bool obs_source_convert_render_framebuffer_srgb(void);
bool obs_source_convert_render_framebuffer_srgb(void)
{
	return gs_framebuffer_srgb_enabled();
}

void obs_source_convert_render_enable_framebuffer_srgb(bool enable);
void obs_source_convert_render_enable_framebuffer_srgb(bool enable)
{
	gs_enable_framebuffer_srgb(enable);
}

gs_texture_t *obs_source_convert_render_texrender_texture(const gs_texrender_t *texrender);
gs_texture_t *obs_source_convert_render_texrender_texture(const gs_texrender_t *texrender)
{
	return gs_texrender_get_texture(texrender);
}

gs_eparam_t *obs_source_convert_render_param(gs_effect_t *effect, const char *name);
gs_eparam_t *obs_source_convert_render_param(gs_effect_t *effect, const char *name)
{
	return gs_effect_get_param_by_name(effect, name);
}

void obs_source_convert_render_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_convert_render_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture_srgb(param, tex);
}

void obs_source_convert_render_set_float(gs_eparam_t *param, float value);
void obs_source_convert_render_set_float(gs_eparam_t *param, float value)
{
	gs_effect_set_float(param, value);
}

void obs_source_convert_render_blend_push(void);
void obs_source_convert_render_blend_push(void)
{
	gs_blend_state_push();
}

void obs_source_convert_render_blend_function(int src, int dest);
void obs_source_convert_render_blend_function(int src, int dest)
{
	gs_blend_function((enum gs_blend_type)src, (enum gs_blend_type)dest);
}

size_t obs_source_convert_render_technique_begin(gs_technique_t *tech);
size_t obs_source_convert_render_technique_begin(gs_technique_t *tech)
{
	return gs_technique_begin(tech);
}

void obs_source_convert_render_begin_pass(gs_technique_t *tech, size_t pass);
void obs_source_convert_render_begin_pass(gs_technique_t *tech, size_t pass)
{
	gs_technique_begin_pass(tech, pass);
}

void obs_source_convert_render_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height);
void obs_source_convert_render_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	gs_draw_sprite(tex, flip, width, height);
}

void obs_source_convert_render_end_pass(gs_technique_t *tech);
void obs_source_convert_render_end_pass(gs_technique_t *tech)
{
	gs_technique_end_pass(tech);
}

void obs_source_convert_render_technique_end(gs_technique_t *tech);
void obs_source_convert_render_technique_end(gs_technique_t *tech)
{
	gs_technique_end(tech);
}

void obs_source_convert_render_blend_pop(void);
void obs_source_convert_render_blend_pop(void)
{
	gs_blend_state_pop();
}
