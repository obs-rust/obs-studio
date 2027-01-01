#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's regions of interest (obs-output,
 * ffi/encoder_regions.rs, #7706) needs from C: where the list and the count of
 * its changes are, and their mutex. They stay in the C struct, because the
 * unchanged C tests read and write them there. The mutex is locked here, not
 * from Rust: on Windows, C and Rust can link two pthread libraries with
 * different mutex types. */

struct obs_encoder_regions obs_encoder_regions_of(obs_encoder_t *encoder)
{
	return (struct obs_encoder_regions){&encoder->roi.da, &encoder->roi_increment};
}

void obs_encoder_regions_lock(obs_encoder_t *encoder)
{
	pthread_mutex_lock(&encoder->roi_mutex);
}

void obs_encoder_regions_unlock(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->roi_mutex);
}
