#include "libobs/build/libobs.pch.h"

/* The output steps of obs_output_audio() (#5655). The Rust core runs them in
 * the original's order; C keeps the NULL check and its diagnostic,
 * flag_encoded(), the output's own audio, the first occupied slot
 * (get_first_audio_encoder_index(), whose rule is already
 * output_slots::first_slot) and obs_encoder_audio(), so no layout is
 * mirrored. */
static inline bool flag_encoded(const struct obs_output *output);
static bool get_first_audio_encoder_index(const struct obs_output *output, size_t *index);

bool obs_output_audio_valid(const obs_output_t *output);
bool obs_output_audio_encoded(const obs_output_t *output);
audio_t *obs_output_audio_own(const obs_output_t *output);
bool obs_output_audio_first_encoder(const obs_output_t *output, size_t *index);
audio_t *obs_output_audio_encoder_audio(const obs_output_t *output, size_t index);

bool obs_output_audio_valid(const obs_output_t *output)
{
	return obs_output_valid(output, "obs_output_audio");
}

bool obs_output_audio_encoded(const obs_output_t *output)
{
	return flag_encoded(output);
}

audio_t *obs_output_audio_own(const obs_output_t *output)
{
	return output->audio;
}

bool obs_output_audio_first_encoder(const obs_output_t *output, size_t *index)
{
	return get_first_audio_encoder_index(output, index);
}

audio_t *obs_output_audio_encoder_audio(const obs_output_t *output, size_t index)
{
	return obs_encoder_audio(output->audio_encoders[index]);
}
