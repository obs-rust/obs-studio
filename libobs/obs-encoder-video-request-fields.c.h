#include "libobs/build/libobs.pch.h"

/* What the Rust owner of the video that an encoder asks for (obs-core,
 * ffi/encoder_video_request.rs, #7706) needs from C: where the fields are. They
 * stay in struct obs_encoder, because the unchanged C tests read and write them
 * there. */
struct obs_encoder_video_request obs_encoder_video_request_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_video_request){
		.type = &encoder->info.type,
		.scaled_width = &encoder->scaled_width,
		.scaled_height = &encoder->scaled_height,
		.gpu_scale_type = &encoder->gpu_scale_type,
		.preferred_format = &encoder->preferred_format,
		.preferred_space = &encoder->preferred_space,
		.preferred_range = &encoder->preferred_range,
	};
}
