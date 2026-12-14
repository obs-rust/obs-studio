#include "libobs/build/libobs.pch.h"

/* The unity-local data_active() and prepare_audio() of obs-output.c.h's
 * group that the original default_raw_audio_callback() calls, for the C
 * reference's isolated group libobs.ported-output-raw-audio-callback
 * (#6757). data_active() forwards to the live adapter of
 * obs-output-raw-audio-callback-fields.c.h in libobs.core-output, which
 * calls the helper itself; prepare_audio() to obs_output_prepare_audio(),
 * the same body the live forwarder of obs-output-prepare-audio-fields.c.h
 * reaches. The original runs the same code as before. */
bool obs_output_raw_audio_callback_data_active(struct obs_output *output);
bool obs_output_prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new);

static inline bool data_active(struct obs_output *output)
{
	return obs_output_raw_audio_callback_data_active(output);
}

static inline bool prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	return obs_output_prepare_audio(output, old, new);
}
