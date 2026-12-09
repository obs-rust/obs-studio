/******************************************************************************
    Copyright (C) 2026 pkv <pkv@obsproject.com>
    Copyright (C) 2026 by the obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "libobs/build/libobs.pch.h"

enum {
	mmix_period_frames = 256,
};

struct monitoring_mix_source {
	obs_source_t *source;
	struct obs_monitoring_mix_source_handle *engine;
};

struct monitoring_mix_output {
	monitoring_mix_output_callback_t callback;
	void *param;
};

struct monitoring_mix_data {
	DARRAY(struct monitoring_mix_source *) sources;
	DARRAY(struct monitoring_mix_output) outputs;

	uint32_t sample_rate;
	uint32_t channels;
	uint32_t block_size;

	pthread_mutex_t sources_mutex;
	pthread_mutex_t outputs_mutex;

	pthread_t mix_thread;
	volatile bool shutting_down;

	float mix_buffer[MAX_AUDIO_CHANNELS][mmix_period_frames];
};

static uint32_t mmix_do_mixing(struct monitoring_mix_data *mix_data)
{
	uint32_t mixed_frames = 0;
	float *mix_planes[MAX_AUDIO_CHANNELS] = {0};

	for (uint32_t channel = 0; channel < mix_data->channels; channel++) {
		memset(mix_data->mix_buffer[channel], 0, (size_t)mix_data->block_size * sizeof(float));
		mix_planes[channel] = mix_data->mix_buffer[channel];
	}

	pthread_mutex_lock(&mix_data->sources_mutex);

	for (size_t i = 0; i < mix_data->sources.num; i++) {
		struct monitoring_mix_source *mix_source = mix_data->sources.array[i];
		const uint32_t source_frames = obs_monitoring_mix_source_mix(mix_source->engine, mix_planes,
									     mix_data->channels, mix_data->block_size,
									     mix_source->source->user_volume);
		if (source_frames > mixed_frames) {
			mixed_frames = source_frames;
		}
	}

	pthread_mutex_unlock(&mix_data->sources_mutex);

	if (mixed_frames > 0) {
		obs_monitoring_mix_clamp(mix_planes, mix_data->channels, mixed_frames);
	}

	return mixed_frames;
}

static void mmix_dispatch_outputs(struct monitoring_mix_data *mix_data, uint32_t frames)
{
	if (!mix_data || frames == 0 || frames > mmix_period_frames) {
		return;
	}

	struct audio_data audio = {
		.frames = frames,
		.timestamp = os_gettime_ns(),
	};

	for (uint32_t channel = 0; channel < mix_data->channels; channel++) {
		audio.data[channel] = (uint8_t *)mix_data->mix_buffer[channel];
	}

	pthread_mutex_lock(&mix_data->outputs_mutex);

	for (size_t i = 0; i < mix_data->outputs.num; i++) {
		const struct monitoring_mix_output *output = &mix_data->outputs.array[i];
		output->callback(output->param, &audio);
	}

	pthread_mutex_unlock(&mix_data->outputs_mutex);
}

static void *mmix_sources_thread(void *param)
{
	struct monitoring_mix_data *mix_data = param;
	uint64_t elapsed_frames = 0;
	const uint64_t start_time = os_gettime_ns();

	os_set_thread_name("audio-monitoring: mix thread");

	while (!os_atomic_load_bool(&mix_data->shutting_down)) {
		elapsed_frames += mix_data->block_size;
		const uint64_t deadline = start_time + audio_frames_to_ns(mix_data->sample_rate, elapsed_frames);
		os_sleepto_ns_fast(deadline);
		if (os_atomic_load_bool(&mix_data->shutting_down)) {
			break;
		}
		const uint32_t mixed_frames = mmix_do_mixing(mix_data);
		if (mixed_frames > 0) {
			mmix_dispatch_outputs(mix_data, mixed_frames);
		}
	}

	return NULL;
}

struct monitoring_mix_data *monitoring_mix_create(uint32_t sample_rate, uint32_t channels)
{
	if (sample_rate == 0 || channels == 0 || channels > MAX_AUDIO_CHANNELS) {
		return NULL;
	}

	struct monitoring_mix_data *mix_data = bzalloc(sizeof(struct monitoring_mix_data));
	if (!mix_data) {
		return NULL;
	}

	mix_data->sample_rate = sample_rate;
	mix_data->channels = channels;
	mix_data->block_size = mmix_period_frames;
	da_init(mix_data->sources);
	da_init(mix_data->outputs);

	pthread_mutex_init_value(&mix_data->sources_mutex);
	pthread_mutex_init_value(&mix_data->outputs_mutex);

	if (pthread_mutex_init(&mix_data->sources_mutex, NULL) != 0) {
		goto fail_sources_mutex;
	}

	if (pthread_mutex_init(&mix_data->outputs_mutex, NULL) != 0) {
		goto fail_outputs_mutex;
	}

	if (pthread_create(&mix_data->mix_thread, NULL, mmix_sources_thread, mix_data) != 0) {
		goto fail;
	}

	return mix_data;

fail:
	pthread_mutex_destroy(&mix_data->outputs_mutex);
fail_outputs_mutex:
	pthread_mutex_destroy(&mix_data->sources_mutex);
fail_sources_mutex:
	da_free(mix_data->outputs);
	da_free(mix_data->sources);
	bfree(mix_data);
	return NULL;
}

static void mmix_on_source_play(void *param, obs_source_t *source, const struct audio_data *audio_data, bool muted)
{
	UNUSED_PARAMETER(muted);
	struct monitoring_mix_source *mix_source = (struct monitoring_mix_source *)param;

	if (!source || !param || source != mix_source->source || !audio_data || !audio_data->data[0]) {
		return;
	}

	if (os_atomic_load_long(&source->activate_refs) == 0) {
		return;
	}

	struct monitoring_mix_data *mix_data = obs->audio.monitoring_mix;
	if (!mix_data) {
		return;
	}

	const float *planes[MAX_AUDIO_CHANNELS] = {0};
	for (uint32_t channel = 0; channel < mix_data->channels; channel++) {
		planes[channel] = (const float *)audio_data->data[channel];
	}

	const bool decouple_audio = source->async_unbuffered && source->async_decoupled;
	obs_monitoring_mix_source_push(mix_source->engine, planes, mix_data->channels, audio_data->frames,
				       audio_data->timestamp, os_gettime_ns(), source->last_frame_ts,
				       source->sync_offset, decouple_audio);
}

struct monitoring_mix_source *monitoring_mix_add_source(obs_source_t *source)
{
	struct monitoring_mix_data *mix_data = obs->audio.monitoring_mix;
	if (!source || !mix_data || os_atomic_load_bool(&mix_data->shutting_down)) {
		return NULL;
	}

	struct monitoring_mix_source *mix_source = bzalloc(sizeof(*mix_source));
	if (!mix_source) {
		return NULL;
	}

	mix_source->source = source;
	const bool source_has_video = (source->info.output_flags & OBS_SOURCE_VIDEO) != 0;
	mix_source->engine =
		obs_monitoring_mix_source_create(mix_data->sample_rate, mix_data->channels, source_has_video);
	if (!mix_source->engine) {
		bfree(mix_source);
		return NULL;
	}

	pthread_mutex_lock(&mix_data->sources_mutex);
	if (os_atomic_load_bool(&mix_data->shutting_down)) {
		pthread_mutex_unlock(&mix_data->sources_mutex);
		obs_monitoring_mix_source_destroy(mix_source->engine);
		bfree(mix_source);
		return NULL;
	}
	if (source->monitoring_mix_source) {
		struct monitoring_mix_source *existing = source->monitoring_mix_source;
		pthread_mutex_unlock(&mix_data->sources_mutex);
		obs_monitoring_mix_source_destroy(mix_source->engine);
		bfree(mix_source);
		return existing;
	}

	da_push_back(mix_data->sources, &mix_source);
	source->monitoring_mix_source = mix_source;
	obs_source_add_audio_capture_callback(source, mmix_on_source_play, mix_source);
	pthread_mutex_unlock(&mix_data->sources_mutex);

	return mix_source;
}

void monitoring_mix_remove_source(struct monitoring_mix_data *mix_data, struct monitoring_mix_source *mix_source)
{
	if (!mix_data || !mix_source) {
		return;
	}

	bool found = false;

	pthread_mutex_lock(&mix_data->sources_mutex);
	for (size_t i = 0; i < mix_data->sources.num; i++) {
		if (mix_data->sources.array[i] == mix_source) {
			da_erase(mix_data->sources, i);
			found = true;
			break;
		}
	}
	if (found && mix_source->source && mix_source->source->monitoring_mix_source == mix_source) {
		mix_source->source->monitoring_mix_source = NULL;
	}
	pthread_mutex_unlock(&mix_data->sources_mutex);

	if (!found) {
		return;
	}

	if (mix_source->source) {
		obs_source_remove_audio_capture_callback(mix_source->source, mmix_on_source_play, mix_source);
	}

	obs_monitoring_mix_source_destroy(mix_source->engine);
	bfree(mix_source);
}

bool monitoring_mix_output_connect(struct monitoring_mix_data *mix_data, monitoring_mix_output_callback_t callback,
				   void *param)
{
	if (!mix_data || !callback) {
		return false;
	}

	pthread_mutex_lock(&mix_data->outputs_mutex);
	for (size_t i = 0; i < mix_data->outputs.num; i++) {
		if (mix_data->outputs.array[i].callback == callback && mix_data->outputs.array[i].param == param) {
			pthread_mutex_unlock(&mix_data->outputs_mutex);
			return true;
		}
	}

	struct monitoring_mix_output out = {
		.callback = callback,
		.param = param,
	};
	da_push_back(mix_data->outputs, &out);
	pthread_mutex_unlock(&mix_data->outputs_mutex);
	return true;
}

void monitoring_mix_output_disconnect(struct monitoring_mix_data *mix_data, monitoring_mix_output_callback_t callback,
				      void *param)
{
	if (!mix_data || !callback) {
		return;
	}

	pthread_mutex_lock(&mix_data->outputs_mutex);
	for (size_t i = 0; i < mix_data->outputs.num; i++) {
		if (mix_data->outputs.array[i].callback == callback && mix_data->outputs.array[i].param == param) {
			da_erase(mix_data->outputs, i);
			break;
		}
	}
	pthread_mutex_unlock(&mix_data->outputs_mutex);
}

void monitoring_mix_destroy(struct monitoring_mix_data *mix_data)
{
	if (!mix_data) {
		return;
	}

	os_atomic_set_bool(&mix_data->shutting_down, true);
	pthread_join(mix_data->mix_thread, NULL);

	while (mix_data->sources.num > 0) {
		monitoring_mix_remove_source(mix_data, mix_data->sources.array[mix_data->sources.num - 1]);
	}

	pthread_mutex_destroy(&mix_data->outputs_mutex);
	pthread_mutex_destroy(&mix_data->sources_mutex);
	da_free(mix_data->outputs);
	da_free(mix_data->sources);
	bfree(mix_data);
}
