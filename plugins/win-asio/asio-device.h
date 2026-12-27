/******************************************************************************
    Copyright (C) 2022-2026 pkv <pkv@obsproject.com>
    Copyright (C) 2026 by the obs-rust contributors

    This file is part of win-asio.
    It uses the Steinberg ASIO SDK, which is licensed under the GNU GPL v3.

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

#pragma once

#include "plugins/win-asio/asio-common.h"
#include "plugins/win-asio/asio-compat.h"
#include "plugins/win-asio/asio-format.h"
#include "plugins/win-asio/iasiodrv.h"
#include "plugins/win-asio/obs-asio-rust.h"

#include <util/darray.h>
#include <util/threading.h>

#include <stdbool.h>
#include <stdint.h>
#include <windows.h>

#define MAX_ASIO_CLIENTS 32
struct asio_data;

struct asio_output_route {
	int mix_index;     /* index of the OBS track played by the device output channel (0-5 or 6 for monitoring) */
	int channel_index; /* index of the channel of the OBS track */
};

struct asio_device {
	char device_name[64];

	IASIO *asio;
	DWORD com_thread_id;
	CLSID clsid;

	long total_num_input_chans;
	long total_num_output_chans;
	char input_channel_names[MAX_DEVICE_CHANNELS][MAX_CH_NAME_LENGTH];
	char output_channel_names[MAX_DEVICE_CHANNELS][MAX_CH_NAME_LENGTH];

	ASIOBufferInfo buffer_infos[MAX_DEVICE_CHANNELS * 2];
	float *in_buffers[MAX_DEVICE_CHANNELS];
	float *io_buffer_space;
	float *silent_buffers;

	long current_buffer_size;
	long buffer_granularity;
	DARRAY(long) supported_buffer_sizes;
	long min_buffer_size;
	long max_buffer_size;
	long preferred_buffer_size;
	bool should_use_preferred_size;

	DARRAY(double) supported_sample_rates;
	double current_sample_rate;

	int current_bit_depth;
	long current_block_size_samples;
	asio_sample_format input_format[MAX_DEVICE_CHANNELS];
	asio_sample_format output_format[MAX_DEVICE_CHANNELS];

	ASIOClockSource clocks[MAX_DEVICE_CHANNELS];
	int num_clock_sources;

	ASIOCallbacks callbacks;
	volatile bool called_back;
	volatile long buffer_callbacks_in_progress;

	bool is_open;
	volatile bool is_started;
	bool driver_failure;
	volatile bool need_to_reset;
	bool buffers_created;
	bool post_output;
	volatile bool capture_started;

	long input_latency;
	long output_latency;
	int xruns;
	char errorstring[256];

	int device_slot_index;

	/* Capture Audio (device ==> OBS) in an 'ASIO Input' source. */
	struct asio_data *obs_clients[MAX_ASIO_CLIENTS];
	int current_nb_clients;

	/* Output Audio (OBS ==> device) in an 'ASIO Output' output. */
	struct asio_data *obs_output_client;
	struct asio_output_route output_routes[MAX_DEVICE_CHANNELS];

	/* Lock-free Rust SPSC bank, software clock PLL, cached OBS audio info,
	 * active-input mask, and deferred RT diagnostic flags (rust/obs-asio). */
	struct obs_asio_bank *rust_bank;
	struct obs_asio_pll *clock_pll;
	volatile bool latencies_dirty;

	/* Decoupled lock-free input capture ring and non-RT consumer thread (#8112). */
	struct obs_asio_input_ring *input_ring;
	float *input_consumer_space;
	float *input_consumer_buffers[MAX_DEVICE_CHANNELS];
	float *input_consumer_silence;
	os_event_t *input_event;
	pthread_t input_thread;
	bool input_thread_started;
	volatile bool input_thread_running;

	/* Hardware-clock monitoring_mix_pull bridge (#6434). */
	uint32_t (*hw_pull_fn)(void *ctx, uint32_t frames);
	void *hw_pull_ctx;
	bool hw_clock_acquired;
};

extern struct asio_device *current_asio_devices[MAX_NUM_ASIO_DEVICES];

struct asio_device *asio_device_create(const char *name, CLSID clsid, int device_slot_index);
void asio_device_destroy(struct asio_device *dev);
void asio_device_test(struct asio_device *dev);

void asio_device_open(struct asio_device *dev, double sample_rate, long buffer_size_samples);
void asio_device_close(struct asio_device *dev);

void asio_device_dispose_buffers(struct asio_device *dev);
bool asio_device_clear_output_fifos(struct asio_device *dev);

void asio_device_reload_channel_names(struct asio_device *dev);
void asio_device_refresh_active_input_mask(struct asio_device *dev);
void asio_device_refresh_audio_info(struct asio_device *dev);
void asio_device_read_latencies(struct asio_device *dev);
void asio_device_poll_deferred_warnings(struct asio_device *dev);

void asio_device_reset_request(struct asio_device *dev);
long asio_device_asio_message_callback(struct asio_device *dev, long selector, long value, void *message, double *opt);
void asio_device_callback(struct asio_device *dev, long buffer_index);
void asio_device_callback_time_info(struct asio_device *dev, const ASIOTime *time_info, long buffer_index);

double asio_device_get_sample_rate(struct asio_device *dev);
long asio_device_get_preferred_buffer_size(struct asio_device *dev);

void asio_device_show_control_panel(struct asio_device *dev);
struct asio_device *asio_device_find_by_name(const char *name);
