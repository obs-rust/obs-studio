#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h that the original
 * obs_output_actual_start() calls, for the C reference's isolated group
 * libobs.ported-output-actual-start (#6252). It forwards to the live adapter
 * obs-output-actual-start-fields.c.h in libobs.core-output, which calls the
 * helper itself, so the original runs the same code as before. */
bool obs_output_actual_start_entry_delay_active(const obs_output_t *output);

static inline bool delay_active(const struct obs_output *output)
{
	return obs_output_actual_start_entry_delay_active(output);
}
