#include "libobs/build/libobs.pch.h"

/* The encoder steps of obs_encoder_set_audio() (#5653). The Rust core runs
 * them in the original's order; C keeps the NULL check and its diagnostic,
 * the fields, the name lookup and the sample rate call, so no layout is
 * mirrored. */
bool obs_encoder_set_audio_valid(obs_encoder_t *encoder);
int obs_encoder_set_audio_type(const obs_encoder_t *encoder);
bool obs_encoder_set_audio_active(const obs_encoder_t *encoder);
const char *obs_encoder_set_audio_name(const obs_encoder_t *encoder);
void obs_encoder_set_audio_media(obs_encoder_t *encoder, audio_t *audio);
uint32_t obs_encoder_set_audio_sample_rate(const audio_t *audio);
void obs_encoder_set_audio_timebase(obs_encoder_t *encoder, uint32_t num, uint32_t den);

bool obs_encoder_set_audio_valid(obs_encoder_t *encoder)
{
	return obs_encoder_valid(encoder, "obs_encoder_set_audio");
}

int obs_encoder_set_audio_type(const obs_encoder_t *encoder)
{
	return (int)encoder->info.type;
}

bool obs_encoder_set_audio_active(const obs_encoder_t *encoder)
{
	return os_atomic_load_bool(&encoder->active);
}

const char *obs_encoder_set_audio_name(const obs_encoder_t *encoder)
{
	return obs_encoder_get_name(encoder);
}

void obs_encoder_set_audio_media(obs_encoder_t *encoder, audio_t *audio)
{
	encoder->media = audio;
}

uint32_t obs_encoder_set_audio_sample_rate(const audio_t *audio)
{
	return audio_output_get_sample_rate(audio);
}

void obs_encoder_set_audio_timebase(obs_encoder_t *encoder, uint32_t num, uint32_t den)
{
	encoder->timebase_num = num;
	encoder->timebase_den = den;
}
