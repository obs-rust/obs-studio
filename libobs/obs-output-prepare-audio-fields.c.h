#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust prepare_audio() (#6729), the raw-audio
 * packet a raw output receives: the output's flags, its video start, its
 * pause mutex and the last video timestamp read under it, its sample rate,
 * planes and sample size. Rust decides which are read, in which order, and
 * the packet it writes. Hidden in libobs: not EXPORT.
 *
 * prepare_audio() is static in obs-output.c.h's unity group, where
 * default_raw_audio_callback() calls it: the inline forwarder below keeps
 * that name for it, on the hybrid's Rust body or the C reference's original
 * (libobs.ported-output-prepare-audio). */

bool obs_output_prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new);

static inline bool prepare_audio(struct obs_output *output, const struct audio_data *old, struct audio_data *new)
{
	return obs_output_prepare_audio(output, old, new);
}

uint32_t obs_output_prepare_audio_flags(const struct obs_output *output);
uint32_t obs_output_prepare_audio_flags(const struct obs_output *output)
{
	return output->info.flags;
}

uint64_t obs_output_prepare_audio_video_start_ts(const struct obs_output *output);
uint64_t obs_output_prepare_audio_video_start_ts(const struct obs_output *output)
{
	return output->video_start_ts;
}

void obs_output_prepare_audio_set_video_start_ts(struct obs_output *output, uint64_t ts);
void obs_output_prepare_audio_set_video_start_ts(struct obs_output *output, uint64_t ts)
{
	output->video_start_ts = ts;
}

void obs_output_prepare_audio_lock_pause(struct obs_output *output);
void obs_output_prepare_audio_lock_pause(struct obs_output *output)
{
	pthread_mutex_lock(&output->pause.mutex);
}

uint64_t obs_output_prepare_audio_last_video_ts(const struct obs_output *output);
uint64_t obs_output_prepare_audio_last_video_ts(const struct obs_output *output)
{
	return output->pause.last_video_ts;
}

void obs_output_prepare_audio_unlock_pause(struct obs_output *output);
void obs_output_prepare_audio_unlock_pause(struct obs_output *output)
{
	pthread_mutex_unlock(&output->pause.mutex);
}

size_t obs_output_prepare_audio_sample_rate(const struct obs_output *output);
size_t obs_output_prepare_audio_sample_rate(const struct obs_output *output)
{
	return output->sample_rate;
}

size_t obs_output_prepare_audio_planes(const struct obs_output *output);
size_t obs_output_prepare_audio_planes(const struct obs_output *output)
{
	return output->planes;
}

size_t obs_output_prepare_audio_audio_size(const struct obs_output *output);
size_t obs_output_prepare_audio_audio_size(const struct obs_output *output)
{
	return output->audio_size;
}
