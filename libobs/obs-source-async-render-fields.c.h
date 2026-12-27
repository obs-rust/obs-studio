#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_render_async_video() (declared in
 * obs-source.c.h, no EXPORT; obs-source::ffi::source_async_render, #5941),
 * each one access of obs-source-async-render.c.h: the first texture,
 * async_active, async_textures_stale, the profiler's begin and end, the
 * source's colour space (convert_video_space() of async_format and
 * async_trc), the default effect, the current colour space, linear sRGB,
 * async_linear_alpha, the SDR white level, the technique and param lookups,
 * the float and texture sets, the technique and pass calls, async_rotation,
 * the matrix and blend stacks, async_width, async_height, the texrender and
 * its texture, the framebuffer sRGB flag, async_flip and the sprite. The
 * caller passes a live source and runs in the graphics context the render
 * holds. */

/* The values the Rust core passes as numbers. */
_Static_assert(GS_BLEND_ONE == 1, "GS_BLEND_ONE");
_Static_assert(GS_BLEND_INVSRCALPHA == 5, "GS_BLEND_INVSRCALPHA");
_Static_assert(GS_FLIP_V == 2, "GS_FLIP_V");
_Static_assert(sizeof(enum gs_blend_type) == sizeof(int), "enum gs_blend_type is passed as int");
_Static_assert(sizeof(enum obs_source_draw_technique) == sizeof(int), "the technique is passed as int");

gs_texture_t *obs_source_async_render_texture(const obs_source_t *source);
gs_texture_t *obs_source_async_render_texture(const obs_source_t *source)
{
	return source->async_textures[0];
}

bool obs_source_async_render_active(obs_source_t *source);
bool obs_source_async_render_active(obs_source_t *source)
{
	return os_atomic_load_bool(&source->async_active);
}

bool obs_source_async_render_stale(obs_source_t *source);
bool obs_source_async_render_stale(obs_source_t *source)
{
	return os_atomic_load_bool(&source->async_textures_stale);
}

uint64_t obs_source_async_render_begin(gs_timer_t **timer);
uint64_t obs_source_async_render_begin(gs_timer_t **timer)
{
	return source_profiler_source_render_begin(timer);
}

void obs_source_async_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer);
void obs_source_async_render_end(obs_source_t *source, uint64_t start, gs_timer_t *timer)
{
	source_profiler_source_render_end(source, start, timer);
}

int obs_source_async_render_space(const obs_source_t *source);
int obs_source_async_render_space(const obs_source_t *source)
{
	return (int)convert_video_space(source->async_format, source->async_trc);
}

gs_effect_t *obs_source_async_render_default_effect(void);
gs_effect_t *obs_source_async_render_default_effect(void)
{
	return obs_get_base_effect(OBS_EFFECT_DEFAULT);
}

int obs_source_async_render_color_space(void);
int obs_source_async_render_color_space(void)
{
	return (int)gs_get_color_space();
}

bool obs_source_async_render_linear_srgb(void);
bool obs_source_async_render_linear_srgb(void)
{
	return gs_get_linear_srgb();
}

bool obs_source_async_render_linear_alpha(const obs_source_t *source);
bool obs_source_async_render_linear_alpha(const obs_source_t *source)
{
	return source->async_linear_alpha;
}

float obs_source_async_render_sdr_white_level(void);
float obs_source_async_render_sdr_white_level(void)
{
	return obs_get_video_sdr_white_level();
}

bool obs_source_async_render_set_linear_srgb(bool linear_srgb);
bool obs_source_async_render_set_linear_srgb(bool linear_srgb)
{
	return gs_set_linear_srgb(linear_srgb);
}

gs_technique_t *obs_source_async_render_technique(gs_effect_t *effect, int technique);
gs_technique_t *obs_source_async_render_technique(gs_effect_t *effect, int technique)
{
	return gs_effect_get_technique(effect,
				       obs_source_draw_technique_name((enum obs_source_draw_technique)technique));
}

gs_eparam_t *obs_source_async_render_param(gs_effect_t *effect, const char *name);
gs_eparam_t *obs_source_async_render_param(gs_effect_t *effect, const char *name)
{
	return gs_effect_get_param_by_name(effect, name);
}

void obs_source_async_render_set_float(gs_eparam_t *param, float value);
void obs_source_async_render_set_float(gs_eparam_t *param, float value)
{
	gs_effect_set_float(param, value);
}

void obs_source_async_render_technique_begin(gs_technique_t *tech);
void obs_source_async_render_technique_begin(gs_technique_t *tech)
{
	gs_technique_begin(tech);
}

void obs_source_async_render_begin_pass(gs_technique_t *tech, size_t pass);
void obs_source_async_render_begin_pass(gs_technique_t *tech, size_t pass)
{
	gs_technique_begin_pass(tech, pass);
}

long obs_source_async_render_rotation(const obs_source_t *source);
long obs_source_async_render_rotation(const obs_source_t *source)
{
	return os_atomic_load_long(&source->async_rotation);
}

void obs_source_async_render_matrix_push(void);
void obs_source_async_render_matrix_push(void)
{
	gs_matrix_push();
}

uint32_t obs_source_async_render_width(const obs_source_t *source);
uint32_t obs_source_async_render_width(const obs_source_t *source)
{
	return source->async_width;
}

uint32_t obs_source_async_render_height(const obs_source_t *source);
uint32_t obs_source_async_render_height(const obs_source_t *source)
{
	return source->async_height;
}

void obs_source_async_render_translate3f(float x, float y, float z);
void obs_source_async_render_translate3f(float x, float y, float z)
{
	gs_matrix_translate3f(x, y, z);
}

void obs_source_async_render_rotaa4f(float x, float y, float z, float angle);
void obs_source_async_render_rotaa4f(float x, float y, float z, float angle)
{
	gs_matrix_rotaa4f(x, y, z, angle);
}

void obs_source_async_render_blend_push(void);
void obs_source_async_render_blend_push(void)
{
	gs_blend_state_push();
}

void obs_source_async_render_blend_function(int src, int dest);
void obs_source_async_render_blend_function(int src, int dest)
{
	gs_blend_function((enum gs_blend_type)src, (enum gs_blend_type)dest);
}

gs_texrender_t *obs_source_async_render_texrender(const obs_source_t *source);
gs_texrender_t *obs_source_async_render_texrender(const obs_source_t *source)
{
	return source->async_texrender;
}

gs_texture_t *obs_source_async_render_texrender_texture(const gs_texrender_t *texrender);
gs_texture_t *obs_source_async_render_texrender_texture(const gs_texrender_t *texrender)
{
	return gs_texrender_get_texture(texrender);
}

bool obs_source_async_render_framebuffer_srgb(void);
bool obs_source_async_render_framebuffer_srgb(void)
{
	return gs_framebuffer_srgb_enabled();
}

void obs_source_async_render_enable_framebuffer_srgb(bool enable);
void obs_source_async_render_enable_framebuffer_srgb(bool enable)
{
	gs_enable_framebuffer_srgb(enable);
}

void obs_source_async_render_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_async_render_set_texture_srgb(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture_srgb(param, tex);
}

void obs_source_async_render_set_texture(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_async_render_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture(param, tex);
}

bool obs_source_async_render_flip(const obs_source_t *source);
bool obs_source_async_render_flip(const obs_source_t *source)
{
	return source->async_flip;
}

void obs_source_async_render_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height);
void obs_source_async_render_draw_sprite(gs_texture_t *tex, uint32_t flip, uint32_t width, uint32_t height)
{
	gs_draw_sprite(tex, flip, width, height);
}

void obs_source_async_render_blend_pop(void);
void obs_source_async_render_blend_pop(void)
{
	gs_blend_state_pop();
}

void obs_source_async_render_matrix_pop(void);
void obs_source_async_render_matrix_pop(void)
{
	gs_matrix_pop();
}

void obs_source_async_render_end_pass(gs_technique_t *tech);
void obs_source_async_render_end_pass(gs_technique_t *tech)
{
	gs_technique_end_pass(tech);
}

void obs_source_async_render_technique_end(gs_technique_t *tech);
void obs_source_async_render_technique_end(gs_technique_t *tech)
{
	gs_technique_end(tech);
}
