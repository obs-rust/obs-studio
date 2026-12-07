#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-encoder.c.h that the original full_stop()
 * calls, for the C reference's isolated group libobs.ported-encoder-full-stop
 * (#6293). They forward to the live adapter obs-encoder-full-stop-fields.c.h
 * in libobs.core-output, which calls the helpers themselves, so the original
 * runs the same code as before. */
bool obs_encoder_full_stop_entry_gpu_encode(const obs_encoder_t *encoder);
void obs_encoder_full_stop_entry_remove_connection(obs_encoder_t *encoder, bool shutdown);

static inline bool gpu_encode_available(const struct obs_encoder *encoder)
{
	return obs_encoder_full_stop_entry_gpu_encode(encoder);
}

static void remove_connection(struct obs_encoder *encoder, bool shutdown)
{
	obs_encoder_full_stop_entry_remove_connection(encoder, shutdown);
}
