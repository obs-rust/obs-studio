#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's audio buffers, pts, packet times and time
 * offset (obs-core, ffi/encoder_frames.rs, #7706) needs from C: where the fields
 * are. They stay in struct obs_encoder, because the unchanged C tests read and
 * write them there. */
struct obs_encoder_frames obs_encoder_frames_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_frames){
		.audio_input_buffer = encoder->audio_input_buffer,
		.audio_output_buffer = encoder->audio_output_buffer,
		.cur_pts = &encoder->cur_pts,
		.encoder_packet_times = &encoder->encoder_packet_times.da,
		.offset_usec = &encoder->offset_usec,
	};
}
