#include "libobs/build/libobs.pch.h"

/*
 * The GPU conversion and video mix texture setup, byte for byte out of
 * obs.c.h (#6462): obs_init_gpu_conversion() creates the convert textures
 * for the mix's format, obs_init_gpu_copy_surfaces() its per-slot copy
 * surfaces, obs_init_textures() both plus the render and output textures.
 * All three run inside obs_init_video_mix(). The plan they read is already
 * Rust (obs_video_output_plan()); the obs-core crate owns the decisions.
 * video_mix_plan() is obs.c.h's inline wrapper, out of scope in this unity
 * group, so the plan comes from the export obs-internal.h declares. This
 * file is the C reference and the rollback.
 */

bool obs_init_gpu_conversion(struct obs_core_video_mix *video);
bool obs_init_gpu_copy_surfaces(struct obs_core_video_mix *video, size_t i);
bool obs_init_textures(struct obs_core_video_mix *video);

bool obs_init_gpu_conversion(struct obs_core_video_mix *video)
{
	const struct video_output_info *info = video_output_get_info(video->video);
	const struct obs_video_output_plan plan =
		obs_video_output_plan(info->format, info->colorspace, info->width, info->height);

	video->conversion_needed = plan.conversion_needed;
	for (size_t c = 0; c < NUM_CHANNELS; c++)
		video->conversion_techs[c] = plan.conversion_techs[c];
	video->conversion_width_i = plan.conversion_width_i;
	video->conversion_height_i = plan.conversion_height_i;

	video->using_nv12_tex = info->format == VIDEO_FORMAT_NV12 ? gs_nv12_available() : false;
	video->using_p010_tex = info->format == VIDEO_FORMAT_P010 ? gs_p010_available() : false;

	if (!video->conversion_needed) {
		blog(LOG_INFO, "GPU conversion not available for format: %u", (unsigned int)info->format);
		video->gpu_conversion = false;
		video->using_nv12_tex = false;
		video->using_p010_tex = false;
		blog(LOG_INFO, "NV12 texture support not available");
		return true;
	}

	if (video->using_nv12_tex)
		blog(LOG_INFO, "NV12 texture support enabled");
	else
		blog(LOG_INFO, "NV12 texture support not available");

	if (video->using_p010_tex)
		blog(LOG_INFO, "P010 texture support enabled");
	else
		blog(LOG_INFO, "P010 texture support not available");

	video->convert_textures[0] = NULL;
	video->convert_textures[1] = NULL;
	video->convert_textures[2] = NULL;
	video->convert_textures_encode[0] = NULL;
	video->convert_textures_encode[1] = NULL;
	video->convert_textures_encode[2] = NULL;
	if (video->using_nv12_tex) {
		if (!gs_texture_create_nv12(&video->convert_textures_encode[0], &video->convert_textures_encode[1],
					    info->width, info->height, GS_RENDER_TARGET | GS_SHARED_KM_TEX)) {
			return false;
		}
	} else if (video->using_p010_tex) {
		if (!gs_texture_create_p010(&video->convert_textures_encode[0], &video->convert_textures_encode[1],
					    info->width, info->height, GS_RENDER_TARGET | GS_SHARED_KM_TEX)) {
			return false;
		}
	}

	bool success = true;

	for (size_t c = 0; c < NUM_CHANNELS; c++) {
		const struct obs_video_plane *plane = &plan.planes[c];
		if (plane->format == GS_UNKNOWN)
			continue;
		video->convert_textures[c] =
			gs_texture_create(plane->width, plane->height, plane->format, 1, NULL, GS_RENDER_TARGET);
		if (!video->convert_textures[c])
			success = false;
	}

	if (!success) {
		for (size_t c = 0; c < NUM_CHANNELS; c++) {
			if (video->convert_textures[c]) {
				gs_texture_destroy(video->convert_textures[c]);
				video->convert_textures[c] = NULL;
			}
			if (video->convert_textures_encode[c]) {
				gs_texture_destroy(video->convert_textures_encode[c]);
				video->convert_textures_encode[c] = NULL;
			}
		}
	}

	return success;
}

bool obs_init_gpu_copy_surfaces(struct obs_core_video_mix *video, size_t i)
{
	const struct video_output_info *info = video_output_get_info(video->video);
	const struct obs_video_output_plan plan =
		obs_video_output_plan(info->format, info->colorspace, info->width, info->height);

	for (size_t c = 0; c < NUM_CHANNELS; c++) {
		const struct obs_video_plane *plane = &plan.planes[c];
		if (plane->format == GS_UNKNOWN)
			continue;
		video->copy_surfaces[i][c] = gs_stagesurface_create(plane->width, plane->height, plane->format);
		if (!video->copy_surfaces[i][c])
			return false;
	}

	return true;
}

bool obs_init_textures(struct obs_core_video_mix *video)
{
	const struct video_output_info *info = video_output_get_info(video->video);

	bool success = true;

	const struct obs_video_output_plan plan =
		obs_video_output_plan(info->format, info->colorspace, info->width, info->height);
	const enum gs_color_format format = plan.texture_format;

	for (size_t i = 0; i < NUM_TEXTURES; i++) {
		if (!obs_host_init_encode_copy_surface(video, info->width, info->height, i)) {
			success = false;
			break;
		}

		if (video->gpu_conversion) {
			if (!obs_init_gpu_copy_surfaces(video, i)) {
				success = false;
				break;
			}
		} else {
			video->copy_surfaces[i][0] = gs_stagesurface_create(info->width, info->height, format);
			if (!video->copy_surfaces[i][0]) {
				success = false;
				break;
			}
		}
	}

	video->render_texture =
		gs_texture_create(video->ovi.base_width, video->ovi.base_height, format, 1, NULL, GS_RENDER_TARGET);
	if (!video->render_texture)
		success = false;

	video->output_texture = gs_texture_create(info->width, info->height, format, 1, NULL, GS_RENDER_TARGET);
	if (!video->output_texture)
		success = false;

	if (success) {
		video->render_space = plan.render_space;
	} else {
		for (size_t i = 0; i < NUM_TEXTURES; i++) {
			for (size_t c = 0; c < NUM_CHANNELS; c++) {
				if (video->copy_surfaces[i][c]) {
					gs_stagesurface_destroy(video->copy_surfaces[i][c]);
					video->copy_surfaces[i][c] = NULL;
				}
			}
			if (video->copy_surfaces_encode[i]) {
				gs_stagesurface_destroy(video->copy_surfaces_encode[i]);
				video->copy_surfaces_encode[i] = NULL;
			}
		}

		if (video->render_texture) {
			gs_texture_destroy(video->render_texture);
			video->render_texture = NULL;
		}

		if (video->output_texture) {
			gs_texture_destroy(video->output_texture);
			video->output_texture = NULL;
		}
	}

	return success;
}
