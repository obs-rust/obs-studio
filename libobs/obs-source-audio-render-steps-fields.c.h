#include "libobs/build/libobs.pch.h"

/* Private adapters of the Rust obs_source_audio_render() (obs-internal.h,
 * no EXPORT; obs-source::ffi::source_audio_render_steps, #5923), each one
 * access of obs-source-audio-render-steps.c.h: the route's reads, the
 * submix flag, audio_buf_mutex, audio_pending, audio_ts, audio_mixers and
 * the input size, the buffers the callbacks get, the memsets, the peek and
 * the memcpy, the two plugin callbacks, obs_source_apply_audio_volume() and
 * obs_source_output_audio(). The callers pass a live source; the buffer
 * adapters are reached only with its output (or mix) buffers, a mix below
 * MAX_AUDIO_MIXES and a channel below MAX_AUDIO_CHANNELS. */

/* The Rust side mirrors the callbacks' buffer structs. */
_Static_assert(MAX_AUDIO_MIXES == 6, "MAX_AUDIO_MIXES");
_Static_assert(MAX_AUDIO_CHANNELS == 8, "MAX_AUDIO_CHANNELS");
_Static_assert(sizeof(struct audio_output_data) == sizeof(float *) * MAX_AUDIO_CHANNELS, "audio_output_data");
_Static_assert(sizeof(struct obs_source_audio_mix) == sizeof(struct audio_output_data) * MAX_AUDIO_MIXES,
	       "obs_source_audio_mix");

bool obs_source_audio_render_steps_has_output_buffer(const obs_source_t *source);
bool obs_source_audio_render_steps_has_output_buffer(const obs_source_t *source)
{
	return source->audio_output_buf[0][0] != NULL;
}

bool obs_source_audio_render_steps_has_audio_render(const obs_source_t *source);
bool obs_source_audio_render_steps_has_audio_render(const obs_source_t *source)
{
	return source->info.audio_render != NULL;
}

bool obs_source_audio_render_steps_has_context_data(const obs_source_t *source);
bool obs_source_audio_render_steps_has_context_data(const obs_source_t *source)
{
	return source->context.data != NULL;
}

bool obs_source_audio_render_steps_has_audio_mix(const obs_source_t *source);
bool obs_source_audio_render_steps_has_audio_mix(const obs_source_t *source)
{
	return source->info.audio_mix != NULL;
}

bool obs_source_audio_render_steps_is_submix(const obs_source_t *source);
bool obs_source_audio_render_steps_is_submix(const obs_source_t *source)
{
	return !!(source->info.output_flags & OBS_SOURCE_SUBMIX);
}

void obs_source_audio_render_steps_lock(obs_source_t *source);
void obs_source_audio_render_steps_lock(obs_source_t *source)
{
	pthread_mutex_lock(&source->audio_buf_mutex);
}

void obs_source_audio_render_steps_unlock(obs_source_t *source);
void obs_source_audio_render_steps_unlock(obs_source_t *source)
{
	pthread_mutex_unlock(&source->audio_buf_mutex);
}

void obs_source_audio_render_steps_set_audio_pending(obs_source_t *source, bool pending);
void obs_source_audio_render_steps_set_audio_pending(obs_source_t *source, bool pending)
{
	source->audio_pending = pending;
}

uint64_t obs_source_audio_render_steps_audio_ts(const obs_source_t *source);
uint64_t obs_source_audio_render_steps_audio_ts(const obs_source_t *source)
{
	return source->audio_ts;
}

void obs_source_audio_render_steps_set_audio_ts(obs_source_t *source, uint64_t ts);
void obs_source_audio_render_steps_set_audio_ts(obs_source_t *source, uint64_t ts)
{
	source->audio_ts = ts;
}

uint32_t obs_source_audio_render_steps_audio_mixers(const obs_source_t *source);
uint32_t obs_source_audio_render_steps_audio_mixers(const obs_source_t *source)
{
	return source->audio_mixers;
}

size_t obs_source_audio_render_steps_input_size(const obs_source_t *source);
size_t obs_source_audio_render_steps_input_size(const obs_source_t *source)
{
	return source->audio_input_buf[0].size;
}

uint32_t obs_source_audio_render_steps_snapshot(const obs_source_t *source, size_t mix, float **row, size_t channels);
uint32_t obs_source_audio_render_steps_snapshot(const obs_source_t *source, size_t mix, float **row, size_t channels)
{
	if (!source || !row || mix >= MAX_AUDIO_MIXES || channels > MAX_AUDIO_CHANNELS)
		return 0;

	for (size_t ch = 0; ch < channels; ch++)
		row[ch] = source->audio_output_buf[mix][ch];
	return source->audio_mixers;
}

float *obs_source_audio_render_steps_mix_buf(obs_source_t *source, size_t channel);
float *obs_source_audio_render_steps_mix_buf(obs_source_t *source, size_t channel)
{
	return source->audio_mix_buf[channel];
}

void obs_source_audio_render_steps_clear_output(obs_source_t *source, size_t mix, size_t bytes);
void obs_source_audio_render_steps_clear_output(obs_source_t *source, size_t mix, size_t bytes)
{
	memset(source->audio_output_buf[mix][0], 0, bytes);
	obs_source_audio_zero_cleared(source, mix, bytes);
}

void obs_source_audio_render_steps_clear_mix_buf(obs_source_t *source, size_t bytes);
void obs_source_audio_render_steps_clear_mix_buf(obs_source_t *source, size_t bytes)
{
	memset(source->audio_mix_buf[0], 0, bytes);
}

void obs_source_audio_render_steps_peek_input(obs_source_t *source, size_t channel, size_t size);
void obs_source_audio_render_steps_peek_input(obs_source_t *source, size_t channel, size_t size)
{
	deque_peek_front(&source->audio_input_buf[channel], source->audio_output_buf[0][channel], size);
	obs_source_audio_zero_written(source, 0, channel + 1);
}

void obs_source_audio_render_steps_copy_output(obs_source_t *source, size_t mix, size_t channel, size_t size);
void obs_source_audio_render_steps_copy_output(obs_source_t *source, size_t mix, size_t channel, size_t size)
{
	memcpy(source->audio_output_buf[mix][channel], source->audio_output_buf[0][channel], size);
	obs_source_audio_zero_written(source, mix, channel + 1);
}

bool obs_source_audio_render_steps_audio_render(obs_source_t *source, uint64_t *ts,
						struct obs_source_audio_mix *audio_data, uint32_t mixers,
						size_t channels, size_t sample_rate);
bool obs_source_audio_render_steps_audio_render(obs_source_t *source, uint64_t *ts,
						struct obs_source_audio_mix *audio_data, uint32_t mixers,
						size_t channels, size_t sample_rate)
{
	const bool success =
		source->info.audio_render(source->context.data, ts, audio_data, mixers, channels, sample_rate);
	obs_source_audio_zero_forget(source);
	return success;
}

bool obs_source_audio_render_steps_audio_mix(obs_source_t *source, uint64_t *ts, struct audio_output_data *audio_data,
					     size_t channels, size_t sample_rate);
bool obs_source_audio_render_steps_audio_mix(obs_source_t *source, uint64_t *ts, struct audio_output_data *audio_data,
					     size_t channels, size_t sample_rate)
{
	return source->info.audio_mix(source->context.data, ts, audio_data, channels, sample_rate);
}

void obs_source_audio_render_steps_apply_volume(obs_source_t *source, uint32_t mixers, size_t channels,
						size_t sample_rate);
void obs_source_audio_render_steps_apply_volume(obs_source_t *source, uint32_t mixers, size_t channels,
						size_t sample_rate)
{
	obs_source_apply_audio_volume(source, mixers, channels, sample_rate);
}

/* audio_submix()'s hand-off: the planes as the callback left them. */
void obs_source_audio_render_steps_output_audio(obs_source_t *source, const struct audio_output_data *audio_data,
						size_t channels, size_t sample_rate, uint64_t ts);
void obs_source_audio_render_steps_output_audio(obs_source_t *source, const struct audio_output_data *audio_data,
						size_t channels, size_t sample_rate, uint64_t ts)
{
	struct obs_source_audio audio = {0};

	for (size_t i = 0; i < channels; i++)
		audio.data[i] = (const uint8_t *)audio_data->data[i];

	audio.samples_per_sec = (uint32_t)sample_rate;
	audio.frames = AUDIO_OUTPUT_FRAMES;
	audio.format = AUDIO_FORMAT_FLOAT_PLANAR;
	audio.speakers = (enum speaker_layout)channels;
	audio.timestamp = ts;

	obs_source_output_audio(source, &audio);
}
