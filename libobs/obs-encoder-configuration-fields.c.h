#include "libobs/build/libobs.pch.h"

struct obs_encoder_configuration_fields obs_encoder_configuration_fields(obs_encoder_t *encoder)
{
	return (struct obs_encoder_configuration_fields){&encoder->info.type, &encoder->active, &encoder->initialized,
							 encoder->media, obs_context_name_load(&encoder->context)};
}

bool obs_encoder_configuration_output_size(void *media, uint32_t *width, uint32_t *height)
{
	const struct video_output_info *info = video_output_get_info(media);
	if (!info)
		return false;
	*width = info->width;
	*height = info->height;
	return true;
}
