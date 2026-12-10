#include "libobs/build/libobs.pch.h"

static inline void make_video_info(struct video_output_info *vi, struct obs_video_info *ovi)
{
	vi->name = "video";
	vi->format = ovi->output_format;
	vi->fps_num = ovi->fps_num;
	vi->fps_den = ovi->fps_den;
	vi->width = ovi->output_width;
	vi->height = ovi->output_height;
	vi->range = ovi->range;
	vi->colorspace = ovi->colorspace;
	vi->cache_size = 6;
}

static inline void set_video_matrix(struct obs_core_video_mix *video, struct video_output_info *info)
{
	struct matrix4 mat;
	struct vec4 r_row;

	if (format_is_yuv(info->format)) {
		video_format_get_parameters_for_format(info->colorspace, info->range, info->format, (float *)&mat, NULL,
						       NULL);
		matrix4_inv(&mat, &mat);

		/* swap R and G */
		r_row = mat.x;
		mat.x = mat.y;
		mat.y = r_row;
	} else {
		matrix4_identity(&mat);
	}

	memcpy(video->color_matrix, &mat, sizeof(float) * 16);
}
