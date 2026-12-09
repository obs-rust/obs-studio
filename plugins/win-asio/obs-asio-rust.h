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

struct obs_asio_output_route {
	int32_t mix_index;
	int32_t channel_index;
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

#ifdef __cplusplus
}
#endif
