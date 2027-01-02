#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_shutdown_unstarted() (#6193). The Rust
 * core runs them in the original's order; C keeps the fields,
 * obs_output_needs_encoders() and the shutdown, so no layout is mirrored. The
 * output list and the init mutex have their own owners
 * (obs-encoder-outputs-fields.c.h, obs-encoder-init-lock-fields.c.h, #7706). */
bool obs_encoder_shutdown_unstarted_output_needs(const obs_output_t *output);
void obs_encoder_shutdown_unstarted_shut_down(obs_encoder_t *encoder);

bool obs_encoder_shutdown_unstarted_output_needs(const obs_output_t *output)
{
	return obs_output_needs_encoders(output);
}

void obs_encoder_shutdown_unstarted_shut_down(obs_encoder_t *encoder)
{
	obs_encoder_shutdown(encoder);
}
