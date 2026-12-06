#include "libobs/build/libobs.pch.h"

/* The unity-local helper of obs-output.c.h that the original
 * obs_output_force_stop() calls, for the C reference's isolated group
 * libobs.ported-output-force-stop (#6221). It forwards to the live adapter
 * obs-output-force-stop-fields.c.h in libobs.core-output, which calls the
 * helper itself, so the original runs the same code as before. */
bool obs_output_force_stop_stopping(const obs_output_t *output);

static inline bool stopping(const struct obs_output *output)
{
	return obs_output_force_stop_stopping(output);
}
