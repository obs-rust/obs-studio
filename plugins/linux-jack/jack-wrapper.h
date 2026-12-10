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

#pragma once

#include <jack/jack.h>
#include <obs.h>
#include <util/spsc-fifo.h>
#include <util/threading.h>

struct jack_data {
	obs_source_t *source;

	/* user settings */
	char *device;
	uint_fast8_t channels;
	bool start_jack_server;

	/* server info */
	enum speaker_layout speakers;
	uint_fast32_t samples_per_sec;
	uint_fast32_t bytes_per_frame;

	jack_client_t *jack_client;
	jack_port_t **jack_ports;

	/* Lock-free RT decoupling (#6353): zero locks/allocs/logs on JACK RT thread. */
	struct spsc_fifo rt_rings[MAX_AUDIO_CHANNELS];
	uint64_t rt_last_timestamp;
	volatile long rt_sample_rate;
	volatile long rt_cycle_time_errors;
	volatile long rt_overruns;
	volatile bool rt_running;
	os_sem_t *rt_sem;
	pthread_t init_thread;
	pthread_t consumer_thread;
	bool consumer_thread_started;

	pthread_mutex_t jack_mutex;
};

typedef uint32_t (*jack_mmix_pull_fn)(void *ctx, uint32_t frames);

struct jack_output_data {
	obs_output_t *output;

	/* user settings */
	char *client_name;
	uint_fast8_t channels;
	bool start_jack_server;
	bool use_monitoring;
	size_t mix_idx;

	jack_client_t *jack_client;
	jack_port_t **jack_ports;
	struct spsc_fifo out_rings[MAX_AUDIO_CHANNELS];
	volatile bool active;
	jack_mmix_pull_fn hw_pull_fn;
	void *hw_pull_ctx;
	bool hw_clock_acquired;
	pthread_mutex_t jack_mutex;
};

/**
 * Initialize the jack client and register the input ports
 */
int_fast32_t jack_init(struct jack_data *data);

/**
 * Destroys the jack client and unregisters the input ports
 */
void deactivate_jack(struct jack_data *data);

/**
 * Initialize the jack output client and register the output ports (#6353)
 */
int_fast32_t jack_output_init(struct jack_output_data *data);

/**
 * Destroys the jack output client and unregisters the output ports (#6353)
 */
void deactivate_jack_output(struct jack_output_data *data);
