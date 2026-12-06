#include "libobs/build/libobs.pch.h"

/* The unity-local helpers of obs-output.c.h that the original
 * obs_output_pause() calls, for the C reference's isolated group
 * libobs.ported-output-pause-entry (#6236). They forward to the live adapter
 * obs-output-pause-entry-fields.c.h in libobs.core-output, which calls the
 * helpers themselves, so the original runs the same code as before. */
bool obs_output_pause_entry_encoded(const obs_output_t *output);
bool obs_output_pause_entry_encoded_pause(obs_output_t *output, bool pause);
bool obs_output_pause_entry_raw_pause(obs_output_t *output, bool pause);

static inline bool flag_encoded(const struct obs_output *output)
{
	return obs_output_pause_entry_encoded(output);
}

static bool obs_encoded_output_pause(obs_output_t *output, bool pause)
{
	return obs_output_pause_entry_encoded_pause(output, pause);
}

static bool obs_raw_output_pause(obs_output_t *output, bool pause)
{
	return obs_output_pause_entry_raw_pause(output, pause);
}
