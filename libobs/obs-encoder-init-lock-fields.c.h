#include "libobs/build/libobs.pch.h"

/* What the Rust guard of an encoder's init_mutex (obs-core,
 * ffi/encoder_init_lock.rs, #7706) needs from C. The recursive mutex stays in the C
 * struct, because the unchanged C tests use it there. It is locked here, not from
 * Rust: on Windows, C and Rust can link two pthread libraries with different mutex
 * types. */
void obs_encoder_init_lock_take(struct obs_encoder *encoder);
void obs_encoder_init_lock_take(struct obs_encoder *encoder)
{
	pthread_mutex_lock(&encoder->init_mutex);
}

int obs_encoder_init_lock_try(struct obs_encoder *encoder);
int obs_encoder_init_lock_try(struct obs_encoder *encoder)
{
	return pthread_mutex_trylock(&encoder->init_mutex);
}

void obs_encoder_init_lock_release(struct obs_encoder *encoder);
void obs_encoder_init_lock_release(struct obs_encoder *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}
