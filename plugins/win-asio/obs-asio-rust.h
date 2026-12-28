/******************************************************************************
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

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

struct obs_asio_bank;
struct obs_asio_pll;
struct obs_asio_input_ring;

struct obs_asio_output_route {
	int32_t mix_index;
	int32_t channel_index;
};

struct obs_asio_input_chunk {
	uint32_t frames;
	uint32_t sample_rate;
	uint64_t active_mask;
	uint64_t timestamp_ns;
};

bool obs_asio_format_init(int32_t asio_type, int32_t *out_bit_depth, int32_t *out_byte_stride, bool *out_is_float);
void obs_asio_format_convert_to_float(int32_t asio_type, const uint8_t *src, float *dst, int32_t frames);
void obs_asio_format_convert_from_float(int32_t asio_type, const float *src, uint8_t *dst, int32_t frames);
void obs_asio_format_clear(int32_t asio_type, uint8_t *dst, int32_t frames);

bool obs_asio_is_blacklisted_driver(const char *name, bool debug_build);
int64_t obs_asio_encode_output_route(int32_t mix_index, int32_t channel_index);
struct obs_asio_output_route obs_asio_decode_output_route(int64_t encoded, int32_t channel_count);
uint64_t obs_asio_compute_active_input_mask(const int32_t *routes, size_t client_count, size_t stride);

struct obs_asio_bank *obs_asio_bank_create(uint32_t output_channels, uint32_t block_frames);
void obs_asio_bank_destroy(struct obs_asio_bank *bank);
uint32_t obs_asio_bank_write_channel(const struct obs_asio_bank *bank, uint32_t ch, const float *src, uint32_t frames);
uint32_t obs_asio_bank_render_channel(const struct obs_asio_bank *bank, uint32_t ch, int32_t asio_type, uint8_t *dst,
				      uint32_t frames);
void obs_asio_bank_request_clear(const struct obs_asio_bank *bank);
bool obs_asio_bank_clear_pending(const struct obs_asio_bank *bank);
void obs_asio_bank_poll_clear(const struct obs_asio_bank *bank);
void obs_asio_bank_set_active_input_mask(const struct obs_asio_bank *bank, uint64_t mask);
uint64_t obs_asio_bank_active_input_mask(const struct obs_asio_bank *bank);
void obs_asio_bank_set_audio_info(const struct obs_asio_bank *bank, uint32_t speakers, uint32_t obs_channels);
void obs_asio_bank_audio_info(const struct obs_asio_bank *bank, uint32_t *out_speakers, uint32_t *out_obs_channels);
void obs_asio_bank_note_time_info_compat(const struct obs_asio_bank *bank);
bool obs_asio_bank_take_time_info_warning(const struct obs_asio_bank *bank);
void obs_asio_bank_set_latencies(const struct obs_asio_bank *bank, uint32_t input_samples, uint32_t output_samples);
void obs_asio_bank_latencies(const struct obs_asio_bank *bank, uint32_t *out_input, uint32_t *out_output);
void obs_asio_bank_set_input_monitor_supported(const struct obs_asio_bank *bank, bool supported);
bool obs_asio_bank_input_monitor_supported(const struct obs_asio_bank *bank);
bool obs_asio_bank_is_mirrored(const struct obs_asio_bank *bank);

struct obs_asio_pll *obs_asio_pll_create(double sample_rate);
void obs_asio_pll_destroy(struct obs_asio_pll *pll);
void obs_asio_pll_reset(struct obs_asio_pll *pll, double sample_rate);
uint64_t obs_asio_pll_update(struct obs_asio_pll *pll, uint64_t sample_pos, uint64_t host_now_ns,
			     bool has_driver_sys_ns, uint64_t driver_sys_ns);

uint64_t obs_asio_frames_to_ns(uint64_t frames, uint32_t sample_rate);
uint64_t obs_asio_buffer_start_timestamp_ns(uint64_t callback_end_ts_ns, uint32_t frames, uint32_t sample_rate);

struct obs_asio_input_ring *obs_asio_input_ring_create(uint32_t input_channels, uint32_t capacity_frames);
void obs_asio_input_ring_destroy(struct obs_asio_input_ring *ring);
bool obs_asio_input_ring_push_planar(const struct obs_asio_input_ring *ring, const float *const *planes,
				     uint32_t channel_count, uint32_t frames, uint64_t active_mask,
				     uint64_t timestamp_ns, uint32_t sample_rate);
bool obs_asio_input_ring_drain_chunk(const struct obs_asio_input_ring *ring, float *const *out_planes,
				     uint32_t channel_count, uint32_t max_frames,
				     struct obs_asio_input_chunk *out_chunk);
void obs_asio_input_ring_take_overruns(const struct obs_asio_input_ring *ring, uint64_t *out_events,
				       uint64_t *out_frames);
void obs_asio_input_ring_clear(const struct obs_asio_input_ring *ring);

#ifdef __cplusplus
}
#endif
