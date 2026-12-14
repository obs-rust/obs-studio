#include "libobs/build/libobs.pch.h"

/* The C reference's obs_output_raw_audio_callback(), which each audio mix
 * reaches through the forwarder of obs-output-raw-audio-callback-fields.c.h:
 * the original static default_raw_audio_callback() of
 * obs-output-raw-audio-callback.c.h, later in the same group (#6757). The
 * hybrid's is the Rust one. */
static void default_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in);
void obs_output_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in);

void obs_output_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in)
{
	default_raw_audio_callback(param, mix_idx, in);
}
