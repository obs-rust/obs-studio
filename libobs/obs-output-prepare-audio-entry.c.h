#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_prepare_audio(), which
 * default_raw_audio_callback() reaches through the forwarder of
 * obs-output-prepare-audio-fields.c.h: the original static prepare_audio()
 * of obs-output-prepare-audio.c.h, later in the same group (#6729). The
 * hybrid's is the Rust one. */
static bool prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new);
bool obs_output_prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new);

bool obs_output_prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	return prepare_audio(output, old, new);
}
