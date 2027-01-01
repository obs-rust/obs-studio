#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an audio encoder's format (obs-core,
 * ffi/encoder_audio_format.rs, #7706) needs from C: where the fields are. They
 * stay in struct obs_encoder, because the unchanged C tests read and write them
 * there. */
struct obs_encoder_audio_format obs_encoder_audio_format_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_audio_format){
		.samplerate = &encoder->samplerate,
		.planes = &encoder->planes,
		.blocksize = &encoder->blocksize,
		.framesize = &encoder->framesize,
		.framesize_bytes = &encoder->framesize_bytes,
	};
}
