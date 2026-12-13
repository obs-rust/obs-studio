/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs-ported-video-frame-copy.pch.h"

/* One copy of the plan (obs-video-copy-plan.c): returns where the source
 * ended. */
static const uint8_t *set_gpu_converted_plane(const struct obs_video_copy *copy, const uint8_t *in, uint8_t *out)
{
	if (copy->whole) {
		memcpy(out, in, copy->bytes);
		in += copy->bytes;
	} else {
		for (size_t y = 0; y < copy->rows; y++) {
			memcpy(out, in, copy->bytes);
			out += copy->dst_stride;
			in += copy->src_stride;
		}
	}

	return in;
}

void obs_video_set_gpu_converted_data(struct video_frame *output, const struct video_data *input,
				      const struct video_output_info *info)
{
	const struct obs_video_copy_plan plan =
		obs_video_gpu_copy_plan(info->format, info->width, info->height, input->linesize, output->linesize);
	const uint8_t *after_plane0 = NULL;

	for (size_t i = 0; i < plan.count && i < OBS_VIDEO_COPY_MAX; i++) {
		const struct obs_video_copy *copy = &plan.copies[i];
		const uint8_t *in = copy->src_after_plane0 ? after_plane0 : input->data[i];
		const uint8_t *end = set_gpu_converted_plane(copy, in, output->data[i]);
		if (i == 0)
			after_plane0 = end;
	}
}

/* Not in video-frame.h (media-io/video-frame.c.h): the frame layout
 * video_frame_init() allocates. */
void video_frame_get_linesizes(uint32_t linesize[MAX_AV_PLANES], enum video_format format, uint32_t width);
void video_frame_get_plane_heights(uint32_t heights[MAX_AV_PLANES], enum video_format format, uint32_t height);

/* The bytes video_frame_init() allocates for one frame of the output's
 * format and size: every plane, in one block, each rounded up to the
 * alignment. */
static size_t rgbx_frame_size(const struct video_output_info *info)
{
	uint32_t linesizes[MAX_AV_PLANES] = {0};
	uint32_t heights[MAX_AV_PLANES] = {0};
	size_t alignment = (size_t)base_get_alignment();
	size_t size = 0;

	video_frame_get_linesizes(linesizes, info->format, info->width);
	video_frame_get_plane_heights(heights, info->format, info->height);
	for (size_t i = 0; i < MAX_AV_PLANES; i++) {
		if (!linesizes[i] || !heights[i])
			continue;
		size_t plane = (size_t)linesizes[i] * (size_t)heights[i];
		size += (plane + alignment - 1) & ~(alignment - 1);
	}
	return size;
}

/* How far from output->data[0] the copy writes: the one copy, or rows - 1
 * strides and one row. */
static size_t rgbx_copy_end(const struct obs_video_copy *copy)
{
	if (!copy->bytes)
		return 0;
	if (copy->whole)
		return copy->bytes;
	if (!copy->rows)
		return 0;
	return (size_t)(copy->rows - 1) * (size_t)copy->dst_stride + copy->bytes;
}

/* The copy writes rows of width * 4 bytes (the BGRA staging surface) at the
 * output frame's line size. A plugin or script can reset video with GPU
 * conversion off, or with a format that has none, so the output frame can
 * be narrower: Y800, YUY2, BGR3 and the like, or a short planar frame. When
 * the rows would run past the frame's one allocation (#6506), the frame gets
 * no copy. Into a frame that holds them (a planar frame, over its later
 * planes) the copy runs as it always has. */
static bool rgbx_copy_fits(const struct video_output_info *info, const struct obs_video_copy *copy)
{
	return rgbx_copy_end(copy) <= rgbx_frame_size(info);
}

void obs_video_copy_rgbx_frame(struct video_frame *output, const struct video_data *input,
			       const struct video_output_info *info)
{
	const struct obs_video_copy copy =
		obs_video_rgbx_copy_plan(info->width, info->height, input->linesize[0], output->linesize[0]);

	if (!rgbx_copy_fits(info, &copy))
		return;

	set_gpu_converted_plane(&copy, input->data[0], output->data[0]);
}
