#include "libobs/build/libobs.pch.h"

/* What the Rust owner of the outputs that an encoder is bound to (obs-core,
 * ffi/encoder_media.rs, #7706) needs from C: where the pointers are. They stay in
 * struct obs_encoder, because the unchanged C tests read and write them there. */
struct obs_encoder_media obs_encoder_media_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_media){
		.media = &encoder->media,
		.original_video = &encoder->original_video,
	};
}
