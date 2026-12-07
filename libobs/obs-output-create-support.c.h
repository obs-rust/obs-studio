#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h that the original
 * obs_output_create() calls, for the C reference's isolated group
 * libobs.ported-output-create (#6268). It forwards to the live adapter
 * obs-output-create-fields.c.h in libobs.core-output, which calls the helper
 * itself, so the original runs the same code as before. */
bool obs_output_create_entry_encoded(const obs_output_t *output);

static inline bool flag_encoded(const struct obs_output *output)
{
	return obs_output_create_entry_encoded(output);
}
