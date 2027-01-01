#include "libobs/build/libobs.pch.h"

/* What the Rust owner of an encoder's output list (obs-core,
 * ffi/encoder_outputs.rs, #7706) needs from C: where the list is, and its mutex.
 * The list stays in the C struct, because the unchanged C tests read and write it
 * there. The mutex is locked here, not from Rust: on Windows, C and Rust can link
 * two pthread libraries with different mutex types. */
void obs_encoder_outputs_lock(struct obs_encoder *encoder);
void obs_encoder_outputs_lock(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->outputs_mutex);
}

int obs_encoder_outputs_trylock(struct obs_encoder *encoder);
int obs_encoder_outputs_trylock(struct obs_encoder *encoder)
{
	return pthread_mutex_trylock(&encoder->outputs_mutex);
}

struct darray *obs_encoder_outputs_list(struct obs_encoder *encoder);
struct darray *obs_encoder_outputs_list(struct obs_encoder *encoder)
{
	return &encoder->outputs.da;
}

void obs_encoder_outputs_unlock(struct obs_encoder *encoder);
void obs_encoder_outputs_unlock(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->outputs_mutex);
}
