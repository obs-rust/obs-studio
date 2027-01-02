/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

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
******************************************************************************/

#include "libobs/build/libobs.pch.h"

/* Which encoders take a frame, moved out of gpu_encode_thread()
 * (obs-video-gpu-encode.c.h, #7706): the thread asks once per encoder and frame.
 * True: the encoder encodes the frame, and its packet gets *packet_timebase. */

void handle_encoder_group_reconfigure_request(obs_encoder_t *encoder);

bool obs_gpu_encode_accept(obs_encoder_t *encoder, uint64_t timestamp,
			   struct obs_encoder_packet_timebase *packet_timebase)
{
	uint32_t skip = 0;

	obs_weak_encoder_t **paired = encoder->paired_encoders.array;
	size_t num_paired = encoder->paired_encoders.num;

	if (os_atomic_load_bool(&encoder->gpu_encode_failed))
		return false;

	if (encoder->encoder_group && !encoder->start_ts) {
		struct obs_encoder_group *group = encoder->encoder_group;
		bool ready = false;
		pthread_mutex_lock(&group->mutex);
		ready = obs_encoder_audio_start_group_ready(group->start_timestamp, timestamp);
		pthread_mutex_unlock(&group->mutex);
		if (!ready)
			return false;
	}

	if (!os_atomic_load_bool(&encoder->first_received) && num_paired) {
		bool wait_for_audio = false;

		for (size_t idx = 0; !wait_for_audio && idx < num_paired; idx++) {
			obs_encoder_t *enc = obs_weak_encoder_get_encoder(paired[idx]);
			if (!enc)
				continue;

			if (!os_atomic_load_bool(&enc->first_received) ||
			    obs_encoder_audio_start_paired_late(enc->first_raw_ts, timestamp)) {
				wait_for_audio = true;
			}

			obs_encoder_release(enc);
		}

		if (wait_for_audio)
			return false;
	}

	if (video_pause_check(&encoder->pause, timestamp))
		return false;

	// an explicit counter is used instead of remainder calculation
	// to allow multiple encoders started at the same time to start on
	// the same frame
	skip = encoder->frame_rate_divisor_counter;
	encoder->frame_rate_divisor_counter = obs_encoder_gpu_gates_divisor_inc(skip);
	if (obs_encoder_gpu_gates_divisor_wrap(encoder->frame_rate_divisor_counter, encoder->frame_rate_divisor))
		encoder->frame_rate_divisor_counter = 0;
	if (obs_encoder_gpu_gates_divisor_skip(skip))
		return false;

	handle_encoder_group_reconfigure_request(encoder);

	if (encoder->reconfigure_requested) {
		encoder->reconfigure_requested = false;
		/* Timed for the source profiler (#6085), outside
		 * the encode time */
		const uint64_t start = obs_settings_profiler_begin();
		encoder->info.update(encoder->context.data, encoder->context.settings);
		obs_encoder_settings_profiler_end(encoder, SOURCE_PROFILER_SETTINGS_UPDATE, start);
	}

	if (!encoder->start_ts) {
		encoder->start_ts = timestamp;
		os_atomic_set_bool(&encoder->start_ts_set, true);
	}

	*packet_timebase = obs_encoder_packet_ts_timebase(encoder->timebase_num, encoder->timebase_den,
							  encoder->frame_rate_divisor);
	return true;
}
