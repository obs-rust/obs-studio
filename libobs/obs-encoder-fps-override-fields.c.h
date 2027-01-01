#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's frame rate override (obs-core,
 * ffi/encoder_fps_override.rs, #7706) needs from C: where the pointer is, and the
 * two video output calls. The pointer stays in struct obs_encoder, because the
 * unchanged C tests read and write it there. */
video_t **obs_encoder_fps_override_of(obs_encoder_t *encoder)
{
	return &encoder->fps_override;
}

video_t *obs_encoder_fps_override_create(video_t *video, uint32_t divisor)
{
	return video_output_create_with_frame_rate_divisor(video, divisor);
}

void obs_encoder_fps_override_free(video_t *video)
{
	video_output_free_frame_rate_divisor(video);
}
