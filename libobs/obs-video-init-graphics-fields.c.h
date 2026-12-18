#include "libobs/build/libobs.pch.h"

/* Private field adapters for the Rust obs_init_graphics() (#7183): the
 * struct obs_core_video fields it reads and writes stay C while the order,
 * the gates and the cleanup are the Rust safe core's
 * (obs-core::video_init_graphics). The C reference
 * (obs-video-init-graphics.c.h) stays unmodified. */

struct obs_core_video *obs_video_init_graphics_video(void);
struct obs_core_video *obs_video_init_graphics_video(void)
{
	return &obs->video;
}

graphics_t *obs_video_init_graphics_graphics(const struct obs_core_video *video);
graphics_t *obs_video_init_graphics_graphics(const struct obs_core_video *video)
{
	return video->graphics;
}

graphics_t **obs_video_init_graphics_graphics_slot(struct obs_core_video *video);
graphics_t **obs_video_init_graphics_graphics_slot(struct obs_core_video *video)
{
	return &video->graphics;
}

void obs_video_init_graphics_store_memory_hook(struct obs_core_video *video, const struct gs_memory_hook *hook);
void obs_video_init_graphics_store_memory_hook(struct obs_core_video *video, const struct gs_memory_hook *hook)
{
	video->graphics->memory_hook = hook;
}

void obs_video_init_graphics_store_sdr_white_level(struct obs_core_video *video, float level);
void obs_video_init_graphics_store_sdr_white_level(struct obs_core_video *video, float level)
{
	video->sdr_white_level = level;
}

void obs_video_init_graphics_store_hdr_nominal_peak_level(struct obs_core_video *video, float level);
void obs_video_init_graphics_store_hdr_nominal_peak_level(struct obs_core_video *video, float level)
{
	video->hdr_nominal_peak_level = level;
}

gs_effect_t *obs_video_init_graphics_default_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_default_effect(const struct obs_core_video *video)
{
	return video->default_effect;
}

void obs_video_init_graphics_store_default_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_default_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->default_effect = effect;
}

gs_effect_t *obs_video_init_graphics_default_rect_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_default_rect_effect(const struct obs_core_video *video)
{
	return video->default_rect_effect;
}

void obs_video_init_graphics_store_default_rect_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_default_rect_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->default_rect_effect = effect;
}

gs_effect_t *obs_video_init_graphics_opaque_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_opaque_effect(const struct obs_core_video *video)
{
	return video->opaque_effect;
}

void obs_video_init_graphics_store_opaque_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_opaque_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->opaque_effect = effect;
}

gs_effect_t *obs_video_init_graphics_solid_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_solid_effect(const struct obs_core_video *video)
{
	return video->solid_effect;
}

void obs_video_init_graphics_store_solid_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_solid_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->solid_effect = effect;
}

gs_effect_t *obs_video_init_graphics_repeat_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_repeat_effect(const struct obs_core_video *video)
{
	return video->repeat_effect;
}

void obs_video_init_graphics_store_repeat_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_repeat_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->repeat_effect = effect;
}

gs_effect_t *obs_video_init_graphics_conversion_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_conversion_effect(const struct obs_core_video *video)
{
	return video->conversion_effect;
}

void obs_video_init_graphics_store_conversion_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_conversion_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->conversion_effect = effect;
}

gs_effect_t *obs_video_init_graphics_bicubic_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_bicubic_effect(const struct obs_core_video *video)
{
	return video->bicubic_effect;
}

void obs_video_init_graphics_store_bicubic_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_bicubic_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->bicubic_effect = effect;
}

gs_effect_t *obs_video_init_graphics_lanczos_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_lanczos_effect(const struct obs_core_video *video)
{
	return video->lanczos_effect;
}

void obs_video_init_graphics_store_lanczos_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_lanczos_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->lanczos_effect = effect;
}

gs_effect_t *obs_video_init_graphics_area_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_area_effect(const struct obs_core_video *video)
{
	return video->area_effect;
}

void obs_video_init_graphics_store_area_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_area_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->area_effect = effect;
}

gs_effect_t *obs_video_init_graphics_bilinear_lowres_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_bilinear_lowres_effect(const struct obs_core_video *video)
{
	return video->bilinear_lowres_effect;
}

void obs_video_init_graphics_store_bilinear_lowres_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_bilinear_lowres_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->bilinear_lowres_effect = effect;
}

gs_effect_t *obs_video_init_graphics_premultiplied_alpha_effect(const struct obs_core_video *video);
gs_effect_t *obs_video_init_graphics_premultiplied_alpha_effect(const struct obs_core_video *video)
{
	return video->premultiplied_alpha_effect;
}

void obs_video_init_graphics_store_premultiplied_alpha_effect(struct obs_core_video *video, gs_effect_t *effect);
void obs_video_init_graphics_store_premultiplied_alpha_effect(struct obs_core_video *video, gs_effect_t *effect)
{
	video->premultiplied_alpha_effect = effect;
}

gs_samplerstate_t *obs_video_init_graphics_point_sampler(const struct obs_core_video *video);
gs_samplerstate_t *obs_video_init_graphics_point_sampler(const struct obs_core_video *video)
{
	return video->point_sampler;
}

void obs_video_init_graphics_store_point_sampler(struct obs_core_video *video, gs_samplerstate_t *sampler);
void obs_video_init_graphics_store_point_sampler(struct obs_core_video *video, gs_samplerstate_t *sampler)
{
	video->point_sampler = sampler;
}

gs_texture_t *obs_video_init_graphics_transparent_texture(const struct obs_core_video *video);
gs_texture_t *obs_video_init_graphics_transparent_texture(const struct obs_core_video *video)
{
	return video->transparent_texture;
}

void obs_video_init_graphics_store_transparent_texture(struct obs_core_video *video, gs_texture_t *texture);
void obs_video_init_graphics_store_transparent_texture(struct obs_core_video *video, gs_texture_t *texture)
{
	video->transparent_texture = texture;
}
