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
	mmix_default_period_frames = 256,
	mmix_max_period_frames = 1024,
	mmix_max_snapshot_entries = 256,
};

struct monitoring_mix_source {
	obs_source_t *source;
	struct obs_monitoring_mix_source_handle *engine;
};

struct monitoring_mix_output {
	monitoring_mix_output_callback_t callback;
	void *param;
};

struct mmix_sources_snapshot {
	struct monitoring_mix_source *entries[mmix_max_snapshot_entries];
	size_t count;
};

struct mmix_outputs_snapshot {
	struct monitoring_mix_output entries[mmix_max_snapshot_entries];
	size_t count;
};

struct monitoring_mix_data {
	DARRAY(struct monitoring_mix_source *) sources;
	DARRAY(struct monitoring_mix_output) outputs;

	/* Lock-free double-buffered snapshots for zero-mutex RT monitoring_mix_pull (#6434). */
	struct mmix_sources_snapshot sources_snap[2];
	struct mmix_outputs_snapshot outputs_snap[2];
	volatile long active_sources_snap;
	volatile long active_outputs_snap;
	volatile long pull_in_flight;

	uint32_t sample_rate;
	uint32_t channels;
	volatile long block_size;
	volatile long hw_clock_refs;

	pthread_mutex_t sources_mutex;
	pthread_mutex_t outputs_mutex;

	pthread_t mix_thread;
	volatile bool shutting_down;

	float mix_buffer[MAX_AUDIO_CHANNELS][mmix_max_period_frames];
};

static void mmix_wait_readers_quiescent(struct monitoring_mix_data *mix_data)
{
	while (os_atomic_load_long(&mix_data->pull_in_flight) > 0) {
		os_sleep_ms(0);
	}
}

/* Must be called with sources_mutex held. */
static void mmix_publish_sources_snapshot(struct monitoring_mix_data *mix_data)
{
	const long cur = os_atomic_load_long(&mix_data->active_sources_snap);
	const long next = cur ^ 1;
	struct mmix_sources_snapshot *snap = &mix_data->sources_snap[next];
	const size_t n = mix_data->sources.num > mmix_max_snapshot_entries ? mmix_max_snapshot_entries
									   : mix_data->sources.num;
	for (size_t i = 0; i < n; i++) {
		snap->entries[i] = mix_data->sources.array[i];
	}
	snap->count = n;
	os_atomic_set_long(&mix_data->active_sources_snap, next);
	mmix_wait_readers_quiescent(mix_data);
}

/* Must be called with outputs_mutex held. */
static void mmix_publish_outputs_snapshot(struct monitoring_mix_data *mix_data)
{
	const long cur = os_atomic_load_long(&mix_data->active_outputs_snap);
	const long next = cur ^ 1;
	struct mmix_outputs_snapshot *snap = &mix_data->outputs_snap[next];
	const size_t n = mix_data->outputs.num > mmix_max_snapshot_entries ? mmix_max_snapshot_entries
									   : mix_data->outputs.num;
	for (size_t i = 0; i < n; i++) {
		snap->entries[i] = mix_data->outputs.array[i];
	}
	snap->count = n;
	os_atomic_set_long(&mix_data->active_outputs_snap, next);
	mmix_wait_readers_quiescent(mix_data);
}

/* Strictly lock-free hot path: zero mutexes, zero allocations (#6434). */
static uint32_t mmix_do_mixing_frames(struct monitoring_mix_data *mix_data, uint32_t max_frames)
{
	uint32_t mixed_frames = 0;
	float *mix_planes[MAX_AUDIO_CHANNELS] = {0};

	if (max_frames == 0 || max_frames > mmix_max_period_frames) {
		return 0;
	}

	for (uint32_t channel = 0; channel < mix_data->channels; channel++) {
		memset(mix_data->mix_buffer[channel], 0, (size_t)max_frames * sizeof(float));
		mix_planes[channel] = mix_data->mix_buffer[channel];
	}

	os_atomic_inc_long(&mix_data->pull_in_flight);
	const long idx = os_atomic_load_long(&mix_data->active_sources_snap);
	const struct mmix_sources_snapshot *snap = &mix_data->sources_snap[idx];
	for (size_t i = 0; i < snap->count; i++) {
		struct monitoring_mix_source *mix_source = snap->entries[i];
		const uint32_t source_frames = obs_monitoring_mix_source_mix(mix_source->engine, mix_planes,
									     mix_data->channels, max_frames,
									     mix_source->source->user_volume);
		if (source_frames > mixed_frames) {
			mixed_frames = source_frames;
		}
	}
	os_atomic_dec_long(&mix_data->pull_in_flight);

	if (mixed_frames > 0) {
		obs_monitoring_mix_clamp(mix_planes, mix_data->channels, mixed_frames);
	}

	return mixed_frames;
}

static void mmix_dispatch_outputs(struct monitoring_mix_data *mix_data, uint32_t frames)
{
	if (!mix_data || frames == 0 || frames > mmix_max_period_frames) {
		return;
	}

	struct audio_data audio = {
		.frames = frames,
		.timestamp = os_gettime_ns(),
	};

	for (uint32_t channel = 0; channel < mix_data->channels; channel++) {
		audio.data[channel] = (uint8_t *)mix_data->mix_buffer[channel];
	}

	os_atomic_inc_long(&mix_data->pull_in_flight);
	const long idx = os_atomic_load_long(&mix_data->active_outputs_snap);
	const struct mmix_outputs_snapshot *snap = &mix_data->outputs_snap[idx];
	for (size_t i = 0; i < snap->count; i++) {
		const struct monitoring_mix_output *output = &snap->entries[i];
		output->callback(output->param, &audio);
	}
	os_atomic_dec_long(&mix_data->pull_in_flight);
}

static void *mmix_sources_thread(void *param)
{
	struct monitoring_mix_data *mix_data = param;
	uint64_t elapsed_frames = 0;
	const uint64_t start_time = os_gettime_ns();
	void *high_res_timer = obs_host_monitoring_mix_timer_create();

	os_set_thread_name("audio-monitoring: mix thread");

	while (!os_atomic_load_bool(&mix_data->shutting_down)) {
		const uint32_t block = (uint32_t)os_atomic_load_long(&mix_data->block_size);
		elapsed_frames += block;
		const uint64_t deadline = start_time + audio_frames_to_ns(mix_data->sample_rate, elapsed_frames);
		obs_host_monitoring_mix_sleep_to_ns(high_res_timer, deadline);
		if (os_atomic_load_bool(&mix_data->shutting_down)) {
			break;
		}
		/* Suspend software timer mixing whenever a hardware audio callback
		 * is actively driving monitoring_mix_pull() (#6434). */
		if (os_atomic_load_long(&mix_data->hw_clock_refs) > 0) {
			continue;
		}
		const uint32_t mixed_frames = mmix_do_mixing_frames(mix_data, block);
		if (mixed_frames > 0) {
			mmix_dispatch_outputs(mix_data, mixed_frames);
		}
	}

	obs_host_monitoring_mix_timer_destroy(high_res_timer);
	return NULL;
}

static void mmix_get_info_proc(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	struct monitoring_mix_data *mix_data = obs ? obs->audio.monitoring_mix : NULL;
	if (!mix_data) {
		calldata_set_string(cd, "json", "{\"enabled\":false}");
		return;
	}

	bool mirrored = false;
	size_t source_count = 0;
	pthread_mutex_lock(&mix_data->sources_mutex);
	source_count = mix_data->sources.num;
	if (source_count > 0) {
		mirrored = obs_monitoring_mix_source_is_mirrored(mix_data->sources.array[0]->engine);
	}
	pthread_mutex_unlock(&mix_data->sources_mutex);

	const uint32_t period = (uint32_t)os_atomic_load_long(&mix_data->block_size);
	const long hw_clocks = os_atomic_load_long(&mix_data->hw_clock_refs);
	struct dstr json = {0};
	dstr_printf(&json,
		    "{\"enabled\":true,\"sample_rate\":%u,\"channels\":%u,\"period_frames\":%u,"
		    "\"sources\":%zu,\"ring_backing\":\"%s\",\"clock_mode\":\"%s\",\"hw_clocks\":%ld}",
		    mix_data->sample_rate, mix_data->channels, period, source_count,
		    mirrored ? "mirrored_vm" : "bip_buffer", hw_clocks > 0 ? "hardware_pull" : "timer", hw_clocks);
	calldata_set_string(cd, "json", json.array);
	dstr_free(&json);
}

static uint32_t mmix_hw_pull_trampoline(void *ctx, uint32_t frames)
{
	return monitoring_mix_pull((struct monitoring_mix_data *)ctx, frames);
}

static void mmix_hw_clock_acquire_proc(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	struct monitoring_mix_data *mix_data = obs ? obs->audio.monitoring_mix : NULL;
	const uint32_t period = (uint32_t)calldata_int(cd, "period_frames");
	const bool ok = monitoring_mix_register_hw_clock(mix_data, period);
	calldata_set_bool(cd, "ok", ok);
	calldata_set_ptr(cd, "pull_fn", ok ? (void *)(uintptr_t)mmix_hw_pull_trampoline : NULL);
	calldata_set_ptr(cd, "pull_ctx", ok ? (void *)mix_data : NULL);
}

static void mmix_hw_clock_release_proc(void *param, calldata_t *cd)
{
	UNUSED_PARAMETER(param);
	UNUSED_PARAMETER(cd);
	struct monitoring_mix_data *mix_data = obs ? obs->audio.monitoring_mix : NULL;
	monitoring_mix_unregister_hw_clock(mix_data);
}

bool monitoring_mix_set_period_frames(struct monitoring_mix_data *mix_data, uint32_t period_frames)
{
	if (!mix_data || !obs_monitoring_mix_is_valid_period(period_frames)) {
		return false;
	}
	os_atomic_set_long(&mix_data->block_size, (long)period_frames);
	return true;
}

uint32_t monitoring_mix_get_period_frames(const struct monitoring_mix_data *mix_data)
{
	if (!mix_data) {
		return 0;
	}
	return (uint32_t)os_atomic_load_long(&mix_data->block_size);
}

bool monitoring_mix_register_hw_clock(struct monitoring_mix_data *mix_data, uint32_t period_frames)
{
	if (!mix_data || !obs_monitoring_mix_is_valid_period(period_frames)) {
		return false;
	}
	const long prev = os_atomic_inc_long(&mix_data->hw_clock_refs) - 1;
	if (prev == 0 || period_frames < (uint32_t)os_atomic_load_long(&mix_data->block_size)) {
		os_atomic_set_long(&mix_data->block_size, (long)period_frames);
	}
	return true;
}

void monitoring_mix_unregister_hw_clock(struct monitoring_mix_data *mix_data)
{
	if (!mix_data) {
		return;
	}
	if (os_atomic_load_long(&mix_data->hw_clock_refs) <= 0) {
		return;
	}
	const long now = os_atomic_dec_long(&mix_data->hw_clock_refs);
	if (now <= 0) {
		os_atomic_set_long(&mix_data->hw_clock_refs, 0);
		os_atomic_set_long(&mix_data->block_size, mmix_default_period_frames);
	}
}

uint32_t monitoring_mix_pull(struct monitoring_mix_data *mix_data, uint32_t requested_frames)
{
	if (!mix_data || os_atomic_load_bool(&mix_data->shutting_down) || requested_frames == 0) {
		return 0;
	}
	const uint32_t frames = requested_frames > mmix_max_period_frames ? mmix_max_period_frames : requested_frames;
	const uint32_t mixed_frames = mmix_do_mixing_frames(mix_data, frames);
	if (mixed_frames > 0) {
		mmix_dispatch_outputs(mix_data, mixed_frames);
	}
	return mixed_frames;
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
	os_atomic_set_long(&mix_data->block_size, mmix_default_period_frames);
	os_atomic_set_long(&mix_data->hw_clock_refs, 0);
	os_atomic_set_long(&mix_data->active_sources_snap, 0);
	os_atomic_set_long(&mix_data->active_outputs_snap, 0);
	os_atomic_set_long(&mix_data->pull_in_flight, 0);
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

	if (obs && obs->procs) {
		proc_handler_add(obs->procs, "void get_monitoring_mix_info(out string json)", mmix_get_info_proc, NULL);
		proc_handler_add(
			obs->procs,
			"void monitoring_mix_hw_clock_acquire(in int period_frames, out ptr pull_fn, out ptr pull_ctx, out bool ok)",
			mmix_hw_clock_acquire_proc, NULL);
		proc_handler_add(obs->procs, "void monitoring_mix_hw_clock_release()", mmix_hw_clock_release_proc,
				 NULL);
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
	mmix_publish_sources_snapshot(mix_data);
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
	if (found) {
		mmix_publish_sources_snapshot(mix_data);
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
	mmix_publish_outputs_snapshot(mix_data);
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
			mmix_publish_outputs_snapshot(mix_data);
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
	mmix_wait_readers_quiescent(mix_data);

	while (mix_data->sources.num > 0) {
		monitoring_mix_remove_source(mix_data, mix_data->sources.array[mix_data->sources.num - 1]);
	}

	pthread_mutex_destroy(&mix_data->outputs_mutex);
	pthread_mutex_destroy(&mix_data->sources_mutex);
	da_free(mix_data->outputs);
	da_free(mix_data->sources);
	bfree(mix_data);
}
