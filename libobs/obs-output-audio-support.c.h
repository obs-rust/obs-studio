#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_audio() calls, for the C reference's isolated group
 * libobs.ported-output-audio (#5655). They forward to the live adapter
 * obs-output-audio-fields.c.h in libobs.core-output, which calls the helpers
 * themselves, so the original runs the same code as before. */
bool obs_output_audio_encoded(const obs_output_t *output);
bool obs_output_audio_first_encoder(const obs_output_t *output, size_t *index);

static inline bool flag_encoded(const struct obs_output *output)
{
	return obs_output_audio_encoded(output);
}

static bool get_first_audio_encoder_index(const struct obs_output *output, size_t *index)
{
	return obs_output_audio_first_encoder(output, index);
}
