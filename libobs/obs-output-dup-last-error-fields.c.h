#include "libobs/build/libobs.pch.h"

/* Private adapter for the Rust dup_last_error() (#6725), the copy of an
 * output's last error that its stop signal carries: an encoder's error,
 * copied under that encoder's lock (#2110). Rust walks the output's own
 * error and its encoder slots through the adapters obs_output_get_last_error()
 * reads by. Hidden in libobs: not EXPORT.
 *
 * dup_last_error() is static in obs-output.c.h's unity group, where
 * stop_params_init() calls it: the inline forwarder below keeps that name
 * for it, on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-dup-last-error). */

char *obs_output_dup_last_error(obs_output_t *output);

static inline char *dup_last_error(struct obs_output *output)
{
	return obs_output_dup_last_error(output);
}

char *obs_output_dup_last_error_encoder(obs_encoder_t *encoder);
char *obs_output_dup_last_error_encoder(obs_encoder_t *encoder)
{
	return obs_encoder_dup_last_error(encoder);
}
