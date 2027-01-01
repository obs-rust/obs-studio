/* The production adapter of the Rust owner of an encoder's state flags
 * (libobs/obs-encoder-state-fields.c.h, #7706), compiled here once for every test
 * binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

struct obs_encoder *oracle_encoder_state_new(const bool *flags);
void oracle_encoder_state_read(const struct obs_encoder *encoder, bool *flags);
void oracle_encoder_state_delete(struct obs_encoder *encoder);

/* The three flags are active, paused and initialized. */
struct obs_encoder *oracle_encoder_state_new(const bool *flags)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	os_atomic_set_bool(&encoder->active, flags[0]);
	os_atomic_set_bool(&encoder->paused, flags[1]);
	encoder->initialized = flags[2];
	return encoder;
}

void oracle_encoder_state_read(const struct obs_encoder *encoder, bool *flags)
{
	flags[0] = os_atomic_load_bool(&encoder->active);
	flags[1] = os_atomic_load_bool(&encoder->paused);
	flags[2] = encoder->initialized;
}

void oracle_encoder_state_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

#include "encoder_state_fields.inc"
