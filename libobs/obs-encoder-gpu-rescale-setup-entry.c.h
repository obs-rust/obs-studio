#include "libobs/build/libobs.pch.h"

/* The C reference's obs_encoder_set_up_gpu_rescale(), which
 * obs_encoder_initialize_entry_gpu_rescale() in
 * obs-encoder-initialize-fields.c.h calls: the original static
 * maybe_set_up_gpu_rescale() of obs-encoder-gpu-rescale-setup.c.h, later in
 * the same group (#7077). The hybrid's is the Rust one. */
static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder);
void obs_encoder_set_up_gpu_rescale(obs_encoder_t *encoder);

void obs_encoder_set_up_gpu_rescale(obs_encoder_t *encoder)
{
	maybe_set_up_gpu_rescale(encoder);
}
