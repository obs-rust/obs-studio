#include "libobs/build/libobs.pch.h"

static void encoder_roi_list_video_size(void *media, uint32_t *width, uint32_t *height)
{
	*width = video_output_get_width(media);
	*height = video_output_get_height(media);
}

struct obs_encoder_roi_list_fields obs_encoder_roi_list_fields(obs_encoder_t *encoder)
{
	return (struct obs_encoder_roi_list_fields){&encoder->info.caps, &encoder->scaled_width,
						    &encoder->scaled_height, &encoder->media,
						    encoder_roi_list_video_size};
}
