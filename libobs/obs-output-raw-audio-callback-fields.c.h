#include "libobs/build/libobs.pch.h"

/* Private adapters for the Rust default_raw_audio_callback() (#6757), the
 * audio a raw output receives from each mix it is connected to:
 * data_active(), prepare_audio(), the pause check, the output's audio
 * start, sample size, planes, sample rate and frame count, its per-mix
 * plane buffers and block scratch, its pause mutex and ts_offset read under
 * it, the output profiler's begin and end, and the plugin's raw_audio2 or
 * raw_audio. Rust decides which run, how often and in which order. Hidden
 * in libobs: not EXPORT.
 *
 * default_raw_audio_callback() is static in obs-output.c.h's unity group,
 * where hook_data_capture() connects it and end_data_capture_thread()
 * disconnects it: the inline forwarder below keeps that name (and one
 * address) for both, on the hybrid's Rust body or the C reference's
 * original (libobs.ported-output-raw-audio-callback). */

static inline bool data_active(struct obs_output *output);

void obs_output_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in);

static inline void default_raw_audio_callback(void *param, size_t mix_idx, struct audio_data *in)
{
	obs_output_raw_audio_callback(param, mix_idx, in);
}

bool obs_output_raw_audio_callback_data_active(struct obs_output *output);
bool obs_output_raw_audio_callback_data_active(struct obs_output *output)
{
	return data_active(output);
}

bool obs_output_raw_audio_callback_prepare(struct obs_output *output, const struct audio_data *in,
					   struct audio_data *out);
bool obs_output_raw_audio_callback_prepare(struct obs_output *output, const struct audio_data *in,
					   struct audio_data *out)
{
	return prepare_audio(output, in, out);
}

bool obs_output_raw_audio_callback_pause_check(struct obs_output *output, struct audio_data *out);
bool obs_output_raw_audio_callback_pause_check(struct obs_output *output, struct audio_data *out)
{
	return audio_pause_check(&output->pause, out, output->sample_rate, output->audio_size);
}

uint64_t obs_output_raw_audio_callback_start_ts(const struct obs_output *output);
uint64_t obs_output_raw_audio_callback_start_ts(const struct obs_output *output)
{
	return output->audio_start_ts;
}

void obs_output_raw_audio_callback_set_start_ts(struct obs_output *output, uint64_t ts);
void obs_output_raw_audio_callback_set_start_ts(struct obs_output *output, uint64_t ts)
{
	output->audio_start_ts = ts;
}

size_t obs_output_raw_audio_callback_audio_size(const struct obs_output *output);
size_t obs_output_raw_audio_callback_audio_size(const struct obs_output *output)
{
	return output->audio_size;
}

size_t obs_output_raw_audio_callback_planes(const struct obs_output *output);
size_t obs_output_raw_audio_callback_planes(const struct obs_output *output)
{
	return output->planes;
}

void obs_output_raw_audio_callback_push(struct obs_output *output, size_t mix_idx, size_t plane, const uint8_t *data,
					size_t size);
void obs_output_raw_audio_callback_push(struct obs_output *output, size_t mix_idx, size_t plane, const uint8_t *data,
					size_t size)
{
	deque_push_back(&output->audio_buffer[mix_idx][plane], data, size);
}

size_t obs_output_raw_audio_callback_buffered(const struct obs_output *output, size_t mix_idx);
size_t obs_output_raw_audio_callback_buffered(const struct obs_output *output, size_t mix_idx)
{
	return output->audio_buffer[mix_idx][0].size;
}

uint8_t *obs_output_raw_audio_callback_pop(struct obs_output *output, size_t mix_idx, size_t plane, size_t size);
uint8_t *obs_output_raw_audio_callback_pop(struct obs_output *output, size_t mix_idx, size_t plane, size_t size)
{
	deque_pop_front(&output->audio_buffer[mix_idx][plane], output->audio_data[plane], size);
	return (uint8_t *)output->audio_data[plane];
}

size_t obs_output_raw_audio_callback_sample_rate(const struct obs_output *output);
size_t obs_output_raw_audio_callback_sample_rate(const struct obs_output *output)
{
	return output->sample_rate;
}

size_t obs_output_raw_audio_callback_total_frames(const struct obs_output *output);
size_t obs_output_raw_audio_callback_total_frames(const struct obs_output *output)
{
	return output->total_audio_frames;
}

void obs_output_raw_audio_callback_set_total_frames(struct obs_output *output, size_t frames);
void obs_output_raw_audio_callback_set_total_frames(struct obs_output *output, size_t frames)
{
	output->total_audio_frames = frames;
}

uint64_t obs_output_raw_audio_callback_frames_to_ns(size_t sample_rate, uint64_t frames);
uint64_t obs_output_raw_audio_callback_frames_to_ns(size_t sample_rate, uint64_t frames)
{
	return audio_frames_to_ns(sample_rate, frames);
}

void obs_output_raw_audio_callback_lock_pause(struct obs_output *output);
void obs_output_raw_audio_callback_lock_pause(struct obs_output *output)
{
	pthread_mutex_lock(&output->pause.mutex);
}

uint64_t obs_output_raw_audio_callback_ts_offset(const struct obs_output *output);
uint64_t obs_output_raw_audio_callback_ts_offset(const struct obs_output *output)
{
	return output->pause.ts_offset;
}

void obs_output_raw_audio_callback_unlock_pause(struct obs_output *output);
void obs_output_raw_audio_callback_unlock_pause(struct obs_output *output)
{
	pthread_mutex_unlock(&output->pause.mutex);
}

uint64_t obs_output_raw_audio_callback_profiler_begin(void);
uint64_t obs_output_raw_audio_callback_profiler_begin(void)
{
	return obs_output_profiler_begin();
}

void obs_output_raw_audio_callback_profiler_end(struct obs_output *output, uint64_t start);
void obs_output_raw_audio_callback_profiler_end(struct obs_output *output, uint64_t start)
{
	obs_output_profiler_end(&output->profiler, start);
}

bool obs_output_raw_audio_callback_has_raw_audio2(const struct obs_output *output);
bool obs_output_raw_audio_callback_has_raw_audio2(const struct obs_output *output)
{
	return output->info.raw_audio2 != NULL;
}

void obs_output_raw_audio_callback_raw_audio2(struct obs_output *output, size_t mix_idx, struct audio_data *out);
void obs_output_raw_audio_callback_raw_audio2(struct obs_output *output, size_t mix_idx, struct audio_data *out)
{
	output->info.raw_audio2(output->context.data, mix_idx, out);
}

void obs_output_raw_audio_callback_raw_audio(struct obs_output *output, struct audio_data *out);
void obs_output_raw_audio_callback_raw_audio(struct obs_output *output, struct audio_data *out)
{
	output->info.raw_audio(output->context.data, out);
}
