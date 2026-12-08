/******************************************************************************
    Copyright (C) 2022-2026 pkv <pkv@obsproject.com>

    This file is part of win-asio.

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

#include <media-io/audio-resampler.h>
#include <obs-frontend-api.h>
#include <util/darray.h>
#include <util/platform.h>
#include <util/threading.h>

#define EXTRA_MONITORING_MIX 1
struct asio_device;

struct asio_data {
	/* common */
	struct asio_device *asio_device;
	int asio_client_index[MAX_NUM_ASIO_DEVICES];
	const char *device_name;
	int device_index;
	bool update_channels;
	uint8_t out_channels;
	volatile bool stopping;
	bool initial_update;
	bool driver_loaded;
	bool is_output;
	/* source */
	obs_source_t *source;
	int mix_channels[MAX_AUDIO_CHANNELS];
	volatile bool active;
	/* output */
	obs_output_t *output;
	uint8_t obs_track_channels;
	int64_t output_routing[MAX_DEVICE_CHANNELS];
	audio_resampler_t *monitoring_resampler;
};

bool asio_output_start(void *vptr);
