#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust obs_init_gpu_conversion(),
 * obs_init_gpu_copy_surfaces() and obs_init_textures(). The mix's fields stay
 * in C; Rust decides which of them to write, which texture to create and in
 * what order, and when to clean up (#6462). As in the original, a NULL mix is
 * outside the valid domain: obs_init_video_mix() always passes one. */

video_t *const *obs_video_gpu_conversion_video(const struct obs_core_video_mix *mix);
video_t *const *obs_video_gpu_conversion_video(const struct obs_core_video_mix *mix)
{
	return &mix->video;
}

const struct obs_video_info *obs_video_gpu_conversion_ovi(const struct obs_core_video_mix *mix);
const struct obs_video_info *obs_video_gpu_conversion_ovi(const struct obs_core_video_mix *mix)
{
	return &mix->ovi;
}

void obs_video_gpu_conversion_set_conversion(struct obs_core_video_mix *mix, bool needed, const char *const *techs,
					     float width_i, float height_i);
void obs_video_gpu_conversion_set_conversion(struct obs_core_video_mix *mix, bool needed, const char *const *techs,
					     float width_i, float height_i)
{
	mix->conversion_needed = needed;
	for (size_t c = 0; c < NUM_CHANNELS; c++)
		mix->conversion_techs[c] = techs[c];
	mix->conversion_width_i = width_i;
	mix->conversion_height_i = height_i;
}

bool *obs_video_gpu_conversion_nv12_tex(struct obs_core_video_mix *mix);
bool *obs_video_gpu_conversion_nv12_tex(struct obs_core_video_mix *mix)
{
	return &mix->using_nv12_tex;
}

bool *obs_video_gpu_conversion_p010_tex(struct obs_core_video_mix *mix);
bool *obs_video_gpu_conversion_p010_tex(struct obs_core_video_mix *mix)
{
	return &mix->using_p010_tex;
}

bool *obs_video_gpu_conversion_gpu_conversion(struct obs_core_video_mix *mix);
bool *obs_video_gpu_conversion_gpu_conversion(struct obs_core_video_mix *mix)
{
	return &mix->gpu_conversion;
}

enum gs_color_space *obs_video_gpu_conversion_render_space(struct obs_core_video_mix *mix);
enum gs_color_space *obs_video_gpu_conversion_render_space(struct obs_core_video_mix *mix)
{
	return &mix->render_space;
}

gs_texture_t **obs_video_gpu_conversion_convert_textures(struct obs_core_video_mix *mix);
gs_texture_t **obs_video_gpu_conversion_convert_textures(struct obs_core_video_mix *mix)
{
	return mix->convert_textures;
}

gs_texture_t **obs_video_gpu_conversion_convert_textures_encode(struct obs_core_video_mix *mix);
gs_texture_t **obs_video_gpu_conversion_convert_textures_encode(struct obs_core_video_mix *mix)
{
	return mix->convert_textures_encode;
}

gs_texture_t **obs_video_gpu_conversion_render_texture_slot(struct obs_core_video_mix *mix);
gs_texture_t **obs_video_gpu_conversion_render_texture_slot(struct obs_core_video_mix *mix)
{
	return &mix->render_texture;
}

gs_texture_t **obs_video_gpu_conversion_output_texture_slot(struct obs_core_video_mix *mix);
gs_texture_t **obs_video_gpu_conversion_output_texture_slot(struct obs_core_video_mix *mix)
{
	return &mix->output_texture;
}

gs_stagesurf_t **obs_video_gpu_conversion_copy_surfaces(struct obs_core_video_mix *mix, size_t i);
gs_stagesurf_t **obs_video_gpu_conversion_copy_surfaces(struct obs_core_video_mix *mix, size_t i)
{
	return mix->copy_surfaces[i];
}

gs_stagesurf_t **obs_video_gpu_conversion_copy_surfaces_encode(struct obs_core_video_mix *mix);
gs_stagesurf_t **obs_video_gpu_conversion_copy_surfaces_encode(struct obs_core_video_mix *mix)
{
	return mix->copy_surfaces_encode;
}
