#include "libobs/build/libobs.pch.h"

/* What the Rust owner of the fields that an encoder's encode thread keeps from frame to
 * frame (obs-core, ffi/encoder_loop_state.rs, #7706) needs from C: where they are. They
 * stay in struct obs_encoder, because the unchanged C tests read and write them there. */
struct obs_encoder_loop_state obs_encoder_loop_state_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_loop_state){
		.gpu_encode_failed = &encoder->gpu_encode_failed,
		.frame_rate_divisor_counter = &encoder->frame_rate_divisor_counter,
		.reconfigure_requested = &encoder->reconfigure_requested,
		.last_reconfigure_request = &encoder->last_reconfigure_request,
		.last_handled_reconfigure_request = &encoder->last_handled_reconfigure_request,
	};
}
