#include "libobs/build/libobs.pch.h"

/* Private field adapter for the Rust set_video_matrix() (#6449): the mix's
 * color_matrix stays in C while Rust computes the 16 floats it holds. */

float *obs_video_mix_info_color_matrix(struct obs_core_video_mix *video);
float *obs_video_mix_info_color_matrix(struct obs_core_video_mix *video)
{
	return video->color_matrix;
}
