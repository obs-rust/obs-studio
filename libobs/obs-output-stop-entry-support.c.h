#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_stop() calls, for the C reference's isolated group
 * libobs.ported-output-stop-entry (#6239). They forward to the live adapter
 * obs-output-stop-entry-fields.c.h in libobs.core-output, which calls the
 * helpers themselves, so the original runs the same code as before. */
bool obs_output_stop_entry_active(const obs_output_t *output);
bool obs_output_stop_entry_reconnecting(const obs_output_t *output);
bool obs_output_stop_entry_stopping(const obs_output_t *output);

static inline bool active(const struct obs_output *output)
{
	return obs_output_stop_entry_active(output);
}

static inline bool reconnecting(const struct obs_output *output)
{
	return obs_output_stop_entry_reconnecting(output);
}

static inline bool stopping(const struct obs_output *output)
{
	return obs_output_stop_entry_stopping(output);
}
