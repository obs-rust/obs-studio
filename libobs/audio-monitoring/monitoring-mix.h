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

#pragma once

#include "../obs.h"
#include "../media-io/audio-io.h"

#ifdef __cplusplus
extern "C" {
#endif

struct monitoring_mix_data;
struct monitoring_mix_source;
struct obs_monitoring_mix_source_handle;
struct obs_monitoring_mix_ring_handle;

typedef void (*monitoring_mix_output_callback_t)(void *param, struct audio_data *frames);

struct monitoring_mix_data *monitoring_mix_create(uint32_t sample_rate, uint32_t channels);
void monitoring_mix_destroy(struct monitoring_mix_data *mix_data);
bool monitoring_mix_set_period_frames(struct monitoring_mix_data *mix_data, uint32_t period_frames);
uint32_t monitoring_mix_get_period_frames(const struct monitoring_mix_data *mix_data);
uint32_t monitoring_mix_pull(struct monitoring_mix_data *mix_data, uint32_t requested_frames);
bool monitoring_mix_register_hw_clock(struct monitoring_mix_data *mix_data, uint32_t period_frames);
void monitoring_mix_unregister_hw_clock(struct monitoring_mix_data *mix_data);

struct monitoring_mix_source *monitoring_mix_add_source(obs_source_t *source);

void monitoring_mix_remove_source(struct monitoring_mix_data *mix_data, struct monitoring_mix_source *mix_source);

bool monitoring_mix_output_connect(struct monitoring_mix_data *mix_data, monitoring_mix_output_callback_t callback,
				   void *param);

void monitoring_mix_output_disconnect(struct monitoring_mix_data *mix_data, monitoring_mix_output_callback_t callback,
				      void *param);

/* Internal engine shims backed by rust/obs-audio-monitoring (hybrid) or
 * monitoring-mix-engine-reference.c.h (C reference). Not EXPORT. */
struct obs_monitoring_mix_source_handle *obs_monitoring_mix_source_create(uint32_t sample_rate, uint32_t channels,
									  bool source_has_video);
void obs_monitoring_mix_source_destroy(struct obs_monitoring_mix_source_handle *handle);
void obs_monitoring_mix_source_push(const struct obs_monitoring_mix_source_handle *handle, const float *const *planes,
				    uint32_t channels, uint32_t frames, uint64_t timestamp, uint64_t now_ns,
				    const uint64_t *last_frame_ts, int64_t sync_offset, bool decouple_audio);
uint32_t obs_monitoring_mix_source_mix(const struct obs_monitoring_mix_source_handle *handle, float *const *mix_planes,
				       uint32_t channels, uint32_t max_frames, float volume);
void obs_monitoring_mix_clamp(float *const *mix_planes, uint32_t channels, uint32_t frames);
bool obs_monitoring_mix_is_valid_period(uint32_t frames);
bool obs_monitoring_mix_source_is_mirrored(const struct obs_monitoring_mix_source_handle *handle);

/* Mirrored-VM single-channel SPSC ring shims (#6434, hidden internal ABI). */
struct obs_monitoring_mix_ring_handle *obs_monitoring_mix_ring_create(uint32_t capacity_frames);
void obs_monitoring_mix_ring_destroy(struct obs_monitoring_mix_ring_handle *handle);
uint32_t obs_monitoring_mix_ring_write(const struct obs_monitoring_mix_ring_handle *handle, const float *src,
				       uint32_t frames);
uint32_t obs_monitoring_mix_ring_read(const struct obs_monitoring_mix_ring_handle *handle, float *dst, uint32_t frames);
void obs_monitoring_mix_ring_clear(const struct obs_monitoring_mix_ring_handle *handle);
uint32_t obs_monitoring_mix_ring_readable(const struct obs_monitoring_mix_ring_handle *handle);
bool obs_monitoring_mix_ring_is_mirrored(const struct obs_monitoring_mix_ring_handle *handle);

#ifdef __cplusplus
}
#endif
