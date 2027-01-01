#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_shutdown_unstarted() (#6193). The Rust
 * core runs them in the original's order; C keeps the fields, the init mutex,
 * obs_output_needs_encoders() and the shutdown, so no layout is mirrored. The
 * output list has its own owner (obs-encoder-outputs-fields.c.h, #7706). */
int obs_encoder_shutdown_unstarted_try_init(obs_encoder_t *encoder);
void obs_encoder_shutdown_unstarted_unlock_init(obs_encoder_t *encoder);
bool obs_encoder_shutdown_unstarted_active(const obs_encoder_t *encoder);
bool obs_encoder_shutdown_unstarted_output_needs(const obs_output_t *output);
bool obs_encoder_shutdown_unstarted_initialized(const obs_encoder_t *encoder);
void obs_encoder_shutdown_unstarted_shut_down(obs_encoder_t *encoder);

int obs_encoder_shutdown_unstarted_try_init(obs_encoder_t *encoder)
{
	return pthread_mutex_trylock(&encoder->init_mutex);
}

void obs_encoder_shutdown_unstarted_unlock_init(obs_encoder_t *encoder)
{
	pthread_mutex_unlock(&encoder->init_mutex);
}

bool obs_encoder_shutdown_unstarted_active(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->active);
}

bool obs_encoder_shutdown_unstarted_output_needs(const obs_output_t *output)
{
	return obs_output_needs_encoders(output);
}

bool obs_encoder_shutdown_unstarted_initialized(const obs_encoder_t *encoder)
{
	return encoder->initialized;
}

void obs_encoder_shutdown_unstarted_shut_down(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
	encoder->initialized = false;
}
