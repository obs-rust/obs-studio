#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_begin_helpers_pair() and
 * obs_output_begin_helpers_batch_size(), which obs_output_begin_data_capture()
 * reaches through the forwarders of obs-output-begin-helpers-fields.c.h: the
 * original static pair_encoders() and calculate_batch_size() of
 * obs-output-begin-helpers.c.h, later in the same group (#6713). The
 * hybrid's are the Rust ones. */
static inline void pair_encoders(obs_output_t *output);
static void calculate_batch_size(struct obs_output *output);
void obs_output_begin_helpers_pair(obs_output_t *output);
void obs_output_begin_helpers_batch_size(obs_output_t *output);

void obs_output_begin_helpers_pair(obs_output_t *output)
{
	pair_encoders(output);
}

void obs_output_begin_helpers_batch_size(obs_output_t *output)
{
	calculate_batch_size(output);
}
