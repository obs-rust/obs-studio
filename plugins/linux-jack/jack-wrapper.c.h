/*
Copyright (C) 2015 by Bernd Buschinski <b.buschinski@gmail.com>

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 2 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program.  If not, see <http://www.gnu.org/licenses/>.
*/

#include "plugins/linux-jack/build/linux-jack-nix.pch.h"

#define blog(level, msg, ...) blog(level, "jack-input: " msg, ##__VA_ARGS__)

enum {
	JACK_RT_RING_CAPACITY_FRAMES = 32768,
	JACK_RT_CHUNK_FRAMES = 512,
};

/**
 * Get obs speaker layout from number of channels
 *
 * @param channels number of channels reported by jack
 *
 * @return obs speaker_layout id
 *
 * @note This *might* not work for some rather unusual setups, but should work
 *       fine for the majority of cases.
 */
static enum speaker_layout jack_channels_to_obs_speakers(uint_fast32_t channels)
{
	switch (channels) {
	case 1:
		return SPEAKERS_MONO;
	case 2:
		return SPEAKERS_STEREO;
	case 3:
		return SPEAKERS_2POINT1;
	case 4:
		return SPEAKERS_4POINT0;
	case 5:
		return SPEAKERS_4POINT1;
	case 6:
		return SPEAKERS_5POINT1;
	/* What should we do with 7 channels? */
	/* case 7: return SPEAKERS_...; */
	case 8:
		return SPEAKERS_7POINT1;
	}

	return SPEAKERS_UNKNOWN;
}

struct jack_rt_ts_state {
	uint64_t prev_anchor_end_ts;
	uint64_t last_chunk_ts;
	uint64_t next_expected_ts;
	bool has_emitted;
};

static uint64_t jack_rt_chunk_timestamp_ns(uint64_t end_ts, uint64_t remaining_frames, uint32_t sample_rate)
{
	if (sample_rate == 0)
		return end_ts;
	const uint64_t remaining_ns = util_mul_div64(remaining_frames, 1000000000ULL, (uint64_t)sample_rate);
	return end_ts >= remaining_ns ? end_ts - remaining_ns : 0ULL;
}

static void jack_drain_rt_rings_with_state(struct jack_data *data, struct jack_rt_ts_state *ts_state)
{
	float planes[MAX_AUDIO_CHANNELS][JACK_RT_CHUNK_FRAMES];
	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;

	if (ch_count > 0) {
		for (;;) {
			uint64_t end_ts = 0;
			long batch_avail = 0;
			for (int attempt = 0; attempt < 4; ++attempt) {
				end_ts = __atomic_load_n(&data->rt_last_timestamp, __ATOMIC_ACQUIRE);
				long avail = LONG_MAX;
				for (unsigned int i = 0; i < ch_count; ++i) {
					const long readable = spsc_fifo_readable_frames(&data->rt_rings[i]);
					if (readable < avail)
						avail = readable;
				}
				batch_avail = avail == LONG_MAX ? 0 : avail;
				if (batch_avail <= 0)
					break;
				if (__atomic_load_n(&data->rt_last_timestamp, __ATOMIC_ACQUIRE) == end_ts)
					break;
			}
			if (batch_avail <= 0)
				break;

			const uint32_t sample_rate = (uint32_t)os_atomic_load_long(&data->rt_sample_rate);
			const bool stale_anchor = ts_state && ts_state->has_emitted &&
						  end_ts == ts_state->prev_anchor_end_ts;
			long remaining = batch_avail;

			while (remaining > 0) {
				const long chunk_frames = remaining > JACK_RT_CHUNK_FRAMES ? JACK_RT_CHUNK_FRAMES
											   : remaining;
				uint64_t chunk_ts =
					stale_anchor
						? ts_state->next_expected_ts
						: jack_rt_chunk_timestamp_ns(end_ts, (uint64_t)remaining, sample_rate);
				if (ts_state && ts_state->has_emitted && chunk_ts <= ts_state->last_chunk_ts)
					chunk_ts = ts_state->next_expected_ts;

				struct obs_source_audio out;
				memset(&out, 0, sizeof(out));
				out.speakers = jack_channels_to_obs_speakers(ch_count);
				out.samples_per_sec = sample_rate;
				out.format = AUDIO_FORMAT_FLOAT_PLANAR;
				out.frames = (uint32_t)chunk_frames;
				out.timestamp = chunk_ts;

				for (unsigned int i = 0; i < ch_count; ++i) {
					spsc_fifo_read(&data->rt_rings[i], planes[i], chunk_frames);
					out.data[i] = (uint8_t *)planes[i];
				}

				if (sample_rate > 0) {
					obs_source_output_audio(data->source, &out);
					if (ts_state) {
						ts_state->last_chunk_ts = chunk_ts;
						ts_state->next_expected_ts =
							chunk_ts + util_mul_div64((uint64_t)chunk_frames, 1000000000ULL,
										  (uint64_t)sample_rate);
						ts_state->has_emitted = true;
					}
				}
				remaining -= chunk_frames;
			}

			if (ts_state && sample_rate > 0)
				ts_state->prev_anchor_end_ts = end_ts;
		}
	}

	const long cycle_errs = os_atomic_load_long(&data->rt_cycle_time_errors);
	if (cycle_errs > 0) {
		os_atomic_set_long(&data->rt_cycle_time_errors, 0);
		blog(LOG_WARNING, "jack_get_cycle_times error (%ldx): guessing timestamp", cycle_errs);
	}
	const long overruns = os_atomic_load_long(&data->rt_overruns);
	if (overruns > 0) {
		os_atomic_set_long(&data->rt_overruns, 0);
		blog(LOG_WARNING, "JACK RT ring buffer overrun (%ldx)", overruns);
	}
}

static void jack_drain_rt_rings(struct jack_data *data)
{
	struct jack_rt_ts_state local_state = {0};
	jack_drain_rt_rings_with_state(data, &local_state);
}

/* Strictly RT-safe JACK input callback (#6353):
 * zero locks, zero heap allocations, zero blog(), zero obs_source_output_audio()
 * on JACK's real-time audio thread. */
static int jack_process_callback(jack_nframes_t nframes, void *arg)
{
	struct jack_data *data = (struct jack_data *)arg;
	if (!data || !os_atomic_load_bool(&data->rt_running) || nframes == 0)
		return 0;

	jack_nframes_t current_frames = 0;
	jack_time_t current_usecs = 0;
	jack_time_t next_usecs = 0;
	float period_usecs = 0.0f;
	const uint64_t now = os_gettime_ns();
	const uint32_t sample_rate = (uint32_t)jack_get_sample_rate(data->jack_client);
	if (sample_rate == 0)
		return 0;

	uint64_t end_ts = now;
	if (!jack_get_cycle_times(data->jack_client, &current_frames, &current_usecs, &next_usecs, &period_usecs)) {
		const uint64_t delta_ns = period_usecs > 0.0f ? (uint64_t)((double)period_usecs * 1000.0) : 0ULL;
		const uint64_t start_ts = now >= delta_ns ? now - delta_ns : 0ULL;
		const uint64_t batch_ns = util_mul_div64((uint64_t)nframes, 1000000000ULL, (uint64_t)sample_rate);
		end_ts = start_ts + batch_ns;
	} else {
		os_atomic_inc_long(&data->rt_cycle_time_errors);
	}

	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;
	long min_writable = JACK_RT_RING_CAPACITY_FRAMES;
	for (unsigned int i = 0; i < ch_count; ++i) {
		const long writable = spsc_fifo_writable_frames(&data->rt_rings[i]);
		if (writable < min_writable)
			min_writable = writable;
	}

	if ((long)nframes > min_writable) {
		os_atomic_inc_long(&data->rt_overruns);
		return 0;
	}

	for (unsigned int i = 0; i < ch_count; ++i) {
		const float *jack_buffer = (const float *)jack_port_get_buffer(data->jack_ports[i], nframes);
		if (jack_buffer)
			spsc_fifo_write(&data->rt_rings[i], jack_buffer, (long)nframes);
	}

	os_atomic_set_long(&data->rt_sample_rate, (long)sample_rate);
	__atomic_store_n(&data->rt_last_timestamp, end_ts, __ATOMIC_RELEASE);

	if (pthread_equal(pthread_self(), data->init_thread)) {
		/* Direct synchronous invocation on the non-RT init thread (e.g. unit test harness). */
		jack_drain_rt_rings(data);
	} else if (data->rt_sem) {
		os_sem_post(data->rt_sem);
	}
	return 0;
}

static void *jack_consumer_thread(void *arg)
{
	struct jack_data *data = (struct jack_data *)arg;
	struct jack_rt_ts_state ts_state = {0};

	os_set_thread_name("linux-jack: consumer");

	while (os_atomic_load_bool(&data->rt_running)) {
		if (data->rt_sem)
			os_sem_wait(data->rt_sem);
		if (!os_atomic_load_bool(&data->rt_running))
			break;

		jack_drain_rt_rings_with_state(data, &ts_state);
	}

	return NULL;
}

int_fast32_t jack_init(struct jack_data *data)
{
	pthread_mutex_lock(&data->jack_mutex);

	if (data->jack_client != NULL)
		goto good;

	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;
	if (os_sem_init(&data->rt_sem, 0) != 0) {
		blog(LOG_ERROR, "Failed to initialize JACK RT consumer semaphore");
		goto error;
	}
	for (unsigned int i = 0; i < ch_count; ++i) {
		if (!spsc_fifo_init(&data->rt_rings[i], JACK_RT_RING_CAPACITY_FRAMES)) {
			blog(LOG_ERROR, "Failed to initialize JACK RT ring buffer %u", i);
			goto error;
		}
	}

	os_atomic_set_long(&data->rt_cycle_time_errors, 0);
	os_atomic_set_long(&data->rt_overruns, 0);
	os_atomic_set_long(&data->rt_sample_rate, 0);
	__atomic_store_n(&data->rt_last_timestamp, 0ULL, __ATOMIC_RELAXED);
	data->init_thread = pthread_self();
	os_atomic_set_bool(&data->rt_running, true);

	if (pthread_create(&data->consumer_thread, NULL, jack_consumer_thread, data) != 0) {
		os_atomic_set_bool(&data->rt_running, false);
		blog(LOG_ERROR, "Failed to create JACK consumer thread");
		goto error;
	}
	data->consumer_thread_started = true;

	jack_options_t jack_option = data->start_jack_server ? JackNullOption : JackNoStartServer;

	data->jack_client = jack_client_open(data->device, jack_option, 0);
	if (data->jack_client == NULL) {
		blog(LOG_ERROR,
		     "jack_client_open Error:"
		     "Could not create JACK client! %s",
		     data->device);
		goto error;
	}

	data->jack_ports = (jack_port_t **)bzalloc(sizeof(jack_port_t *) * ch_count);
	for (unsigned int i = 0; i < ch_count; ++i) {
		char port_name[10] = {'\0'};
		snprintf(port_name, sizeof(port_name), "in_%u", i + 1);

		data->jack_ports[i] = jack_port_register(data->jack_client, port_name, JACK_DEFAULT_AUDIO_TYPE,
							 JackPortIsInput | JackPortIsTerminal, 0);
		if (data->jack_ports[i] == NULL) {
			blog(LOG_ERROR,
			     "jack_port_register Error:"
			     "Could not create JACK port! %s",
			     port_name);
			goto error;
		}
	}

	if (jack_set_process_callback(data->jack_client, jack_process_callback, data) != 0) {
		blog(LOG_ERROR, "jack_set_process_callback Error");
		goto error;
	}

	if (jack_activate(data->jack_client) != 0) {
		blog(LOG_ERROR, "jack_activate Error:"
				"Could not activate JACK client!");
		goto error;
	}

good:
	pthread_mutex_unlock(&data->jack_mutex);
	return 0;

error:
	pthread_mutex_unlock(&data->jack_mutex);
	return 1;
}

void deactivate_jack(struct jack_data *data)
{
	pthread_mutex_lock(&data->jack_mutex);

	if (data->jack_client) {
		jack_client_close(data->jack_client);
		if (data->jack_ports != NULL) {
			bfree(data->jack_ports);
			data->jack_ports = NULL;
		}
		data->jack_client = NULL;
	}

	if (data->consumer_thread_started) {
		os_atomic_set_bool(&data->rt_running, false);
		if (data->rt_sem)
			os_sem_post(data->rt_sem);
		pthread_join(data->consumer_thread, NULL);
		data->consumer_thread_started = false;
	}

	for (unsigned int i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		spsc_fifo_free(&data->rt_rings[i]);
	}

	if (data->rt_sem) {
		os_sem_destroy(data->rt_sem);
		data->rt_sem = NULL;
	}

	pthread_mutex_unlock(&data->jack_mutex);
}

/* Strictly RT-safe JACK output callback (#6353): pulls planar f32 directly from
 * lock-free SPSC rings into JACK output ports (zero-filling underruns). */
static int jack_output_process_callback(jack_nframes_t nframes, void *arg)
{
	struct jack_output_data *data = (struct jack_output_data *)arg;
	if (!data || nframes == 0)
		return 0;

	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;
	const bool active = os_atomic_load_bool(&data->active);

	/* Drive monitoring_mix directly on JACK's RT hardware clock (#6434). */
	if (active && data->hw_pull_fn && data->hw_pull_ctx) {
		data->hw_pull_fn(data->hw_pull_ctx, (uint32_t)nframes);
	}

	for (unsigned int i = 0; i < ch_count; ++i) {
		float *jack_buffer = (float *)jack_port_get_buffer(data->jack_ports[i], nframes);
		if (!jack_buffer)
			continue;
		if (!active) {
			memset(jack_buffer, 0, (size_t)nframes * sizeof(float));
			continue;
		}
		spsc_fifo_read(&data->out_rings[i], jack_buffer, (long)nframes);
	}
	return 0;
}

static void jack_output_acquire_hw_clock(struct jack_output_data *data)
{
	if (!data || !data->use_monitoring || data->hw_clock_acquired || !obs_initialized()) {
		return;
	}
	proc_handler_t *ph = obs_get_proc_handler();
	if (!ph) {
		return;
	}
	calldata_t cd = {0};
	calldata_set_int(&cd, "period_frames", 128);
	if (proc_handler_call(ph, "monitoring_mix_hw_clock_acquire", &cd) && calldata_bool(&cd, "ok")) {
		data->hw_pull_fn = (jack_mmix_pull_fn)(uintptr_t)calldata_ptr(&cd, "pull_fn");
		data->hw_pull_ctx = calldata_ptr(&cd, "pull_ctx");
		data->hw_clock_acquired = (data->hw_pull_fn != NULL && data->hw_pull_ctx != NULL);
	}
	calldata_free(&cd);
}

static void jack_output_release_hw_clock(struct jack_output_data *data)
{
	if (!data || !data->hw_clock_acquired) {
		return;
	}
	data->hw_pull_fn = NULL;
	data->hw_pull_ctx = NULL;
	data->hw_clock_acquired = false;
	proc_handler_t *ph = obs_initialized() ? obs_get_proc_handler() : NULL;
	if (ph) {
		calldata_t cd = {0};
		proc_handler_call(ph, "monitoring_mix_hw_clock_release", &cd);
		calldata_free(&cd);
	}
}

int_fast32_t jack_output_init(struct jack_output_data *data)
{
	pthread_mutex_lock(&data->jack_mutex);

	if (data->jack_client != NULL)
		goto good;

	const unsigned int ch_count = (unsigned int)data->channels > MAX_AUDIO_CHANNELS ? MAX_AUDIO_CHANNELS
											: (unsigned int)data->channels;
	for (unsigned int i = 0; i < ch_count; ++i) {
		if (!spsc_fifo_init(&data->out_rings[i], JACK_RT_RING_CAPACITY_FRAMES)) {
			blog(LOG_ERROR, "Failed to initialize JACK output ring buffer %u", i);
			goto error;
		}
	}

	jack_options_t jack_option = data->start_jack_server ? JackNullOption : JackNoStartServer;
	data->jack_client = jack_client_open(data->client_name, jack_option, 0);
	if (data->jack_client == NULL) {
		blog(LOG_ERROR, "jack_client_open Error: Could not create JACK output client! %s", data->client_name);
		goto error;
	}

	data->jack_ports = (jack_port_t **)bzalloc(sizeof(jack_port_t *) * ch_count);
	for (unsigned int i = 0; i < ch_count; ++i) {
		char port_name[12] = {'\0'};
		snprintf(port_name, sizeof(port_name), "out_%u", i + 1);

		data->jack_ports[i] = jack_port_register(data->jack_client, port_name, JACK_DEFAULT_AUDIO_TYPE,
							 JackPortIsOutput | JackPortIsTerminal, 0);
		if (data->jack_ports[i] == NULL) {
			blog(LOG_ERROR, "jack_port_register Error: Could not create JACK output port! %s", port_name);
			goto error;
		}
	}

	if (jack_set_process_callback(data->jack_client, jack_output_process_callback, data) != 0) {
		blog(LOG_ERROR, "jack_set_process_callback Error (output)");
		goto error;
	}

	jack_output_acquire_hw_clock(data);
	os_atomic_set_bool(&data->active, true);
	if (jack_activate(data->jack_client) != 0) {
		os_atomic_set_bool(&data->active, false);
		jack_output_release_hw_clock(data);
		blog(LOG_ERROR, "jack_activate Error: Could not activate JACK output client!");
		goto error;
	}

good:
	pthread_mutex_unlock(&data->jack_mutex);
	return 0;

error:
	pthread_mutex_unlock(&data->jack_mutex);
	return 1;
}

void deactivate_jack_output(struct jack_output_data *data)
{
	pthread_mutex_lock(&data->jack_mutex);

	os_atomic_set_bool(&data->active, false);
	if (data->jack_client) {
		jack_client_close(data->jack_client);
		if (data->jack_ports != NULL) {
			bfree(data->jack_ports);
			data->jack_ports = NULL;
		}
		data->jack_client = NULL;
	}
	jack_output_release_hw_clock(data);

	for (unsigned int i = 0; i < MAX_AUDIO_CHANNELS; ++i) {
		spsc_fifo_free(&data->out_rings[i]);
	}

	pthread_mutex_unlock(&data->jack_mutex);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef blog
