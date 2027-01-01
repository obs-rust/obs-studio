#include "libobs/build/libobs.pch.h"

void *obs_encoder_align_media(const obs_encoder_t *encoder);
void obs_encoder_align_forward(video_t *media, uint64_t timestamp, void (*callback)(void *, struct video_data *),
			       obs_encoder_t *encoder);

void *obs_encoder_align_media(const obs_encoder_t *encoder)
{
	return encoder->media;
}

void obs_encoder_align_forward(video_t *media, uint64_t timestamp, void (*callback)(void *, struct video_data *),
			       obs_encoder_t *encoder)
{
	video_output_align_frame_rate_divisor(media, timestamp, callback, encoder);
}
