#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust update_async_textures() and
 * update_async_texture() (declared in obs-internal.h, no EXPORT;
 * obs-source::ffi::source_async_textures, #5948), each one access of
 * obs-source-async-textures.c.h: the frame's flip, flags, format, range,
 * transfer, max_luminance and colour matrix rows, async_flip,
 * async_linear_alpha, async_gpu_conversion, async_width and async_height,
 * the image upload of a frame plane, the debug marker, the texrender
 * reset, begin and end, obs->video.conversion_effect and its technique and
 * param lookups, the framebuffer sRGB flag, blending, the technique and
 * pass calls, the texture, float, vec4 and range sets,
 * obs->video.hdr_nominal_peak_level (read directly), the SDR white level,
 * the HLG exponent (log10f() in the C's float operations),
 * obs_get_video_hdr_nominal_peak_level() and the draw. The callers pass a
 * live source and frame and run in the graphics context. */

/* The values the Rust core passes as numbers. */
_Static_assert(GS_TRIS == 3, "GS_TRIS");
_Static_assert(sizeof(enum gs_draw_mode) == sizeof(int), "enum gs_draw_mode is passed as int");
_Static_assert(sizeof(enum video_format) == sizeof(int), "enum video_format is passed as int");
_Static_assert(MAX_AV_PLANES == 8, "the Rust core uploads eight planes");

bool obs_source_async_textures_frame_flip(const struct obs_source_frame *frame);
bool obs_source_async_textures_frame_flip(const struct obs_source_frame *frame)
{
	return frame->flip;
}

uint8_t obs_source_async_textures_frame_flags(const struct obs_source_frame *frame);
uint8_t obs_source_async_textures_frame_flags(const struct obs_source_frame *frame)
{
	return frame->flags;
}

int obs_source_async_textures_frame_format(const struct obs_source_frame *frame);
int obs_source_async_textures_frame_format(const struct obs_source_frame *frame)
{
	return (int)frame->format;
}

bool obs_source_async_textures_frame_full_range(const struct obs_source_frame *frame);
bool obs_source_async_textures_frame_full_range(const struct obs_source_frame *frame)
{
	return frame->full_range;
}

uint8_t obs_source_async_textures_frame_trc(const struct obs_source_frame *frame);
uint8_t obs_source_async_textures_frame_trc(const struct obs_source_frame *frame)
{
	return frame->trc;
}

uint16_t obs_source_async_textures_frame_max_luminance(const struct obs_source_frame *frame);
uint16_t obs_source_async_textures_frame_max_luminance(const struct obs_source_frame *frame)
{
	return frame->max_luminance;
}

/* frame->color_matrix[4 * row] to [4 * row + 3], as vec4_set() reads them;
 * row is 0 to 2. */
void obs_source_async_textures_frame_color_row(const struct obs_source_frame *frame, size_t row, float out[4]);
void obs_source_async_textures_frame_color_row(const struct obs_source_frame *frame, size_t row, float out[4])
{
	out[0] = frame->color_matrix[4 * row];
	out[1] = frame->color_matrix[4 * row + 1];
	out[2] = frame->color_matrix[4 * row + 2];
	out[3] = frame->color_matrix[4 * row + 3];
}

void obs_source_async_textures_set_flip(obs_source_t *source, bool flip);
void obs_source_async_textures_set_flip(obs_source_t *source, bool flip)
{
	source->async_flip = flip;
}

void obs_source_async_textures_set_linear_alpha(obs_source_t *source, bool linear_alpha);
void obs_source_async_textures_set_linear_alpha(obs_source_t *source, bool linear_alpha)
{
	source->async_linear_alpha = linear_alpha;
}

bool obs_source_async_textures_gpu_conversion(const obs_source_t *source);
bool obs_source_async_textures_gpu_conversion(const obs_source_t *source)
{
	return source->async_gpu_conversion;
}

uint32_t obs_source_async_textures_width(const obs_source_t *source);
uint32_t obs_source_async_textures_width(const obs_source_t *source)
{
	return source->async_width;
}

uint32_t obs_source_async_textures_height(const obs_source_t *source);
uint32_t obs_source_async_textures_height(const obs_source_t *source)
{
	return source->async_height;
}

/* plane is 0 to MAX_AV_PLANES - 1. */
void obs_source_async_textures_set_image(gs_texture_t *tex, const struct obs_source_frame *frame, size_t plane);
void obs_source_async_textures_set_image(gs_texture_t *tex, const struct obs_source_frame *frame, size_t plane)
{
	gs_texture_set_image(tex, frame->data[plane], frame->linesize[plane], false);
}

void obs_source_async_textures_marker_begin(void);
void obs_source_async_textures_marker_begin(void)
{
	GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_CONVERT_FORMAT, "Convert Format");
}

void obs_source_async_textures_marker_end(void);
void obs_source_async_textures_marker_end(void)
{
	GS_DEBUG_MARKER_END();
}

void obs_source_async_textures_texrender_reset(gs_texrender_t *texrender);
void obs_source_async_textures_texrender_reset(gs_texrender_t *texrender)
{
	gs_texrender_reset(texrender);
}

gs_effect_t *obs_source_async_textures_conversion_effect(void);
gs_effect_t *obs_source_async_textures_conversion_effect(void)
{
	return obs->video.conversion_effect;
}

gs_technique_t *obs_source_async_textures_technique(gs_effect_t *effect, const char *name);
gs_technique_t *obs_source_async_textures_technique(gs_effect_t *effect, const char *name)
{
	return gs_effect_get_technique(effect, name);
}

bool obs_source_async_textures_texrender_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy);
bool obs_source_async_textures_texrender_begin(gs_texrender_t *texrender, uint32_t cx, uint32_t cy)
{
	return gs_texrender_begin(texrender, cx, cy);
}

bool obs_source_async_textures_framebuffer_srgb(void);
bool obs_source_async_textures_framebuffer_srgb(void)
{
	return gs_framebuffer_srgb_enabled();
}

void obs_source_async_textures_enable_framebuffer_srgb(bool enable);
void obs_source_async_textures_enable_framebuffer_srgb(bool enable)
{
	gs_enable_framebuffer_srgb(enable);
}

void obs_source_async_textures_enable_blending(bool enable);
void obs_source_async_textures_enable_blending(bool enable)
{
	gs_enable_blending(enable);
}

void obs_source_async_textures_technique_begin(gs_technique_t *tech);
void obs_source_async_textures_technique_begin(gs_technique_t *tech)
{
	gs_technique_begin(tech);
}

void obs_source_async_textures_begin_pass(gs_technique_t *tech, size_t pass);
void obs_source_async_textures_begin_pass(gs_technique_t *tech, size_t pass)
{
	gs_technique_begin_pass(tech, pass);
}

gs_eparam_t *obs_source_async_textures_param(gs_effect_t *effect, const char *name);
gs_eparam_t *obs_source_async_textures_param(gs_effect_t *effect, const char *name)
{
	return gs_effect_get_param_by_name(effect, name);
}

void obs_source_async_textures_set_texture(gs_eparam_t *param, gs_texture_t *tex);
void obs_source_async_textures_set_texture(gs_eparam_t *param, gs_texture_t *tex)
{
	gs_effect_set_texture(param, tex);
}

void obs_source_async_textures_set_float(gs_eparam_t *param, float value);
void obs_source_async_textures_set_float(gs_eparam_t *param, float value)
{
	gs_effect_set_float(param, value);
}

float obs_source_async_textures_hdr_peak_field(void);
float obs_source_async_textures_hdr_peak_field(void)
{
	return obs->video.hdr_nominal_peak_level;
}

float obs_source_async_textures_sdr_white_level(void);
float obs_source_async_textures_sdr_white_level(void)
{
	return obs_get_video_sdr_white_level();
}

float obs_source_async_textures_hlg_exponent(float hlg_peak_level);
float obs_source_async_textures_hlg_exponent(float hlg_peak_level)
{
	return 0.2f + (0.42f * log10f(hlg_peak_level / 1000.f));
}

float obs_source_async_textures_hdr_peak_level(void);
float obs_source_async_textures_hdr_peak_level(void)
{
	return obs_get_video_hdr_nominal_peak_level();
}

void obs_source_async_textures_set_vec4(gs_eparam_t *param, const float value[4]);
void obs_source_async_textures_set_vec4(gs_eparam_t *param, const float value[4])
{
	struct vec4 vec;
	vec4_set(&vec, value[0], value[1], value[2], value[3]);
	gs_effect_set_vec4(param, &vec);
}

void obs_source_async_textures_set_range_min(gs_eparam_t *param, const struct obs_source_frame *frame);
void obs_source_async_textures_set_range_min(gs_eparam_t *param, const struct obs_source_frame *frame)
{
	gs_effect_set_val(param, frame->color_range_min, sizeof(float) * 3);
}

void obs_source_async_textures_set_range_max(gs_eparam_t *param, const struct obs_source_frame *frame);
void obs_source_async_textures_set_range_max(gs_eparam_t *param, const struct obs_source_frame *frame)
{
	gs_effect_set_val(param, frame->color_range_max, sizeof(float) * 3);
}

void obs_source_async_textures_draw(int mode, uint32_t start, uint32_t count);
void obs_source_async_textures_draw(int mode, uint32_t start, uint32_t count)
{
	gs_draw((enum gs_draw_mode)mode, start, count);
}

void obs_source_async_textures_end_pass(gs_technique_t *tech);
void obs_source_async_textures_end_pass(gs_technique_t *tech)
{
	gs_technique_end_pass(tech);
}

void obs_source_async_textures_technique_end(gs_technique_t *tech);
void obs_source_async_textures_technique_end(gs_technique_t *tech)
{
	gs_technique_end(tech);
}

void obs_source_async_textures_texrender_end(gs_texrender_t *texrender);
void obs_source_async_textures_texrender_end(gs_texrender_t *texrender)
{
	gs_texrender_end(texrender);
}
