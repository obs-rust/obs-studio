#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of libobs.core-output that the original
 * obs_encoder_initialize() calls, for the C reference's isolated group
 * libobs.ported-encoder-initialize (#6285). They forward to the live adapter
 * obs-encoder-initialize-fields.c.h in libobs.core-output, which calls the
 * helpers themselves, so the original runs the same code as before. */
bool obs_encoder_initialize_entry_gpu_encode_available(const obs_encoder_t *encoder);
void obs_encoder_initialize_entry_gpu_rescale(obs_encoder_t *encoder);
void obs_encoder_initialize_entry_init_audio(obs_encoder_t *encoder);

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	return obs_encoder_initialize_entry_gpu_encode_available(encoder);
}

static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder)
{
	obs_encoder_initialize_entry_gpu_rescale(encoder);
}

static void intitialize_audio_encoder(struct obs_encoder *encoder)
{
	obs_encoder_initialize_entry_init_audio(encoder);
}
