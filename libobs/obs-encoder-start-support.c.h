#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-encoder.c.h that the original
 * obs_encoder_start() calls, for the C reference's isolated group
 * libobs.ported-encoder-start (#6282). They forward to the live adapter
 * obs-encoder-start-fields.c.h in libobs.core-output, which calls the helpers
 * themselves, so the original runs the same code as before. */
size_t obs_encoder_start_entry_callback_idx(const obs_encoder_t *encoder, encoded_callback_t new_packet, void *param);
void obs_encoder_start_entry_add_connection(obs_encoder_t *encoder);

static void add_connection(struct obs_encoder *encoder)
{
	obs_encoder_start_entry_add_connection(encoder);
}

static inline size_t get_callback_idx(const struct obs_encoder *encoder, encoded_callback_t new_packet, void *param)
{
	return obs_encoder_start_entry_callback_idx(encoder, new_packet, param);
}
