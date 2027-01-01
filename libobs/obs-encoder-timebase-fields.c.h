#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's timebase and frame rate divisor (obs-core,
 * ffi/encoder_timebase.rs, #7706) needs from C: where the fields are. They stay in
 * struct obs_encoder, because the unchanged C tests read and write them there. */
struct obs_encoder_timebase obs_encoder_timebase_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_timebase){
		.timebase_num = &encoder->timebase_num,
		.timebase_den = &encoder->timebase_den,
		.frame_rate_divisor = &encoder->frame_rate_divisor,
	};
}
