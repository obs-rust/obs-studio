#include "libobs/build/libobs.pch.h"

/* The unity-local data_active() of obs-output.c.h that the original
 * raw_audio_monitoring_callback() calls, for the C reference's isolated
 * group libobs.ported-output-raw-audio-monitoring-callback (#6792). It
 * forwards to the live adapter of
 * obs-output-raw-audio-monitoring-callback-fields.c.h in
 * libobs.core-output, which calls the helper itself, so the original runs
 * the same code as before. */
bool obs_output_raw_audio_monitoring_callback_data_active(struct obs_output *output);

static inline bool data_active(struct obs_output *output)
{
	return obs_output_raw_audio_monitoring_callback_data_active(output);
}
