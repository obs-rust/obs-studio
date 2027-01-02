#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's pairing and start times (obs-core,
 * ffi/encoder_timing.rs, #7706) needs from C: where the fields are. They stay in
 * struct obs_encoder, because the unchanged C tests read and write them there. */
struct obs_encoder_timing obs_encoder_timing_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_timing){
		.first_received = &encoder->first_received,
		.first_raw_ts = &encoder->first_raw_ts,
		.start_ts_set = &encoder->start_ts_set,
		.start_ts = &encoder->start_ts,
		.paired_encoders = &encoder->paired_encoders.da,
	};
}
