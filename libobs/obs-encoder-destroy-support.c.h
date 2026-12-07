#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-encoder-audio-buffers-fields.c.h that the
 * original obs_encoder_destroy() calls, for the C reference's isolated group
 * libobs.ported-encoder-destroy (#6271). It forwards to the live adapter
 * obs-encoder-destroy-fields.c.h in libobs.core-output, which calls the
 * helper itself, so the original runs the same code as before. */
void obs_encoder_destroy_entry_free_audio_buffers(obs_encoder_t *encoder);

static inline void free_audio_buffers(struct obs_encoder *encoder)
{
	obs_encoder_destroy_entry_free_audio_buffers(encoder);
}
