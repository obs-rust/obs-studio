#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h that the original
 * obs_output_remove_encoder() calls, for the C reference's isolated group
 * libobs.ported-output-remove-encoder (#6259). It forwards to the live
 * adapter obs-output-remove-encoder-fields.c.h in libobs.core-output, which
 * calls the helper itself, so the original runs the same code as before. */
bool obs_output_remove_encoder_entry_active(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_remove_encoder_entry_active(output);
}
