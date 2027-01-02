#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's state flags (obs-core, ffi/encoder_state.rs,
 * #7706) needs from C: where they are. They stay in struct obs_encoder, because the
 * unchanged C tests read and write them there. */
struct obs_encoder_state obs_encoder_state_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_state){
		.active = &encoder->active,
		.paused = &encoder->paused,
		.initialized = &encoder->initialized,
	};
}
