/* The production adapter of the Rust owner of what an encoder's encode thread keeps from
 * frame to frame (libobs/obs-encoder-loop-state-fields.c.h, #7706), compiled here once
 * for every test binary, and a test encoder that C fills and reads. */
#define _NO_CRT_STDIO_INLINE
#include "libobs/build/libobs.pch.h"
#include <stdlib.h>

/* As the Rust test has them. */
struct oracle_loop_state {
	uint64_t request;
	uint64_t handled;
	uint32_t counter;
	bool failed;
	bool requested;
};

struct obs_encoder *oracle_encoder_loop_state_new(const struct oracle_loop_state *state);
void oracle_encoder_loop_state_read(const struct obs_encoder *encoder, struct oracle_loop_state *state);
void oracle_encoder_loop_state_delete(struct obs_encoder *encoder);

struct obs_encoder *oracle_encoder_loop_state_new(const struct oracle_loop_state *state)
{
	struct obs_encoder *encoder = calloc(1, sizeof(*encoder));
	if (!encoder)
		abort();
	encoder->last_reconfigure_request = state->request;
	encoder->last_handled_reconfigure_request = state->handled;
	encoder->frame_rate_divisor_counter = state->counter;
	os_atomic_set_bool(&encoder->gpu_encode_failed, state->failed);
	encoder->reconfigure_requested = state->requested;
	return encoder;
}

void oracle_encoder_loop_state_read(const struct obs_encoder *encoder, struct oracle_loop_state *state)
{
	state->request = encoder->last_reconfigure_request;
	state->handled = encoder->last_handled_reconfigure_request;
	state->counter = encoder->frame_rate_divisor_counter;
	state->failed = os_atomic_load_bool(&encoder->gpu_encode_failed);
	state->requested = encoder->reconfigure_requested;
}

void oracle_encoder_loop_state_delete(struct obs_encoder *encoder)
{
	free(encoder);
}

#include "encoder_loop_state_fields.inc"
