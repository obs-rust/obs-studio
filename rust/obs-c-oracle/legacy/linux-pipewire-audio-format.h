/* pipewire-audio.c.h
 *
 * Copyright (C) 2026 by the obs-rust contributors
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 2 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-2.0-or-later
 */

/* The format callbacks of the original plugins/linux-pipewire/pipewire-audio.c.h
 * before the port of the negotiated format and the buffer requests (#7694),
 * without the plugin PCH. The wrapper declares the PipeWire and libobs names
 * they use. */

static void pw_capture_on_param_changed(void *userdata, uint32_t id, const struct spa_pod *param)
{
	struct pw_audio_capture *cap = userdata;
	if (!cap || !param || id != SPA_PARAM_Format) {
		return;
	}

	struct spa_audio_info_raw info;
	memset(&info, 0, sizeof(info));
	if (spa_format_audio_raw_parse(param, &info) < 0) {
		return;
	}

	cap->negotiated = info;
	const uint32_t max_ch = (cap->channels > 0 && cap->channels <= MAX_AUDIO_CHANNELS) ? cap->channels
											   : MAX_AUDIO_CHANNELS;
	const uint32_t ch = info.channels > max_ch ? max_ch : info.channels;
	const uint32_t src_ch = info.channels;
	os_atomic_set_bool(&cap->negotiated_planar, info.format == SPA_AUDIO_FORMAT_F32P);
	os_atomic_set_long(&cap->negotiated_channels, (long)ch);
	os_atomic_set_long(&cap->negotiated_src_channels, (long)src_ch);
	os_atomic_set_long(&cap->negotiated_rate, (long)info.rate);

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	const uint32_t wire_ch = src_ch > 0 ? src_ch : 1u;
	const int32_t blocks = (info.format == SPA_AUDIO_FORMAT_F32P && src_ch > 0) ? (int32_t)src_ch : 1;
	const int32_t stride = (info.format == SPA_AUDIO_FORMAT_F32P) ? (int32_t)sizeof(float)
								      : (int32_t)(sizeof(float) * wire_ch);
	/* The server decides how many frames it hands over at once, not
	 * cap->quantum. PipeWire 1.6 crashes in its data thread when a capture's
	 * buffers are smaller than that (#7669). The latency depends on
	 * PW_KEY_NODE_LATENCY, not on this size. */
	const int32_t min_size = 32 * stride;
	const int32_t max_size = PW_AUDIO_MAX_SERVER_QUANTUM * stride;
	const int32_t data_types = (int32_t)((1u << SPA_DATA_MemFd) | (1u << SPA_DATA_MemPtr));

	const struct spa_pod *params[1];
	params[0] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
					       SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 16),
					       SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(blocks), SPA_PARAM_BUFFERS_size,
					       SPA_POD_CHOICE_RANGE_Int(max_size, min_size, max_size),
					       SPA_PARAM_BUFFERS_stride, SPA_POD_Int(stride),
					       SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(data_types));
	pw_stream_update_params(cap->stream, params, 1);
}

static void pw_output_on_param_changed(void *userdata, uint32_t id, const struct spa_pod *param)
{
	struct pw_audio_output *out = userdata;
	if (!out || !param || id != SPA_PARAM_Format) {
		return;
	}

	uint8_t pod_buf[512];
	struct spa_pod_builder b = SPA_POD_BUILDER_INIT(pod_buf, (uint32_t)sizeof(pod_buf));
	const int32_t blocks = (int32_t)out->channels;
	const int32_t stride = (int32_t)sizeof(float);
	/* The server decides how many frames it hands over at once, not
	 * out->quantum. Size output buffers to PW_AUDIO_MAX_SERVER_QUANTUM
	 * (8192) to match capture (#7669, #8111). */
	const int32_t min_size = 32 * stride;
	const int32_t max_size = PW_AUDIO_MAX_SERVER_QUANTUM * stride;
	const int32_t data_types = (int32_t)((1u << SPA_DATA_MemFd) | (1u << SPA_DATA_MemPtr));

	const struct spa_pod *params[1];
	params[0] = spa_pod_builder_add_object(&b, SPA_TYPE_OBJECT_ParamBuffers, SPA_PARAM_Buffers,
					       SPA_PARAM_BUFFERS_buffers, SPA_POD_CHOICE_RANGE_Int(4, 2, 16),
					       SPA_PARAM_BUFFERS_blocks, SPA_POD_Int(blocks), SPA_PARAM_BUFFERS_size,
					       SPA_POD_CHOICE_RANGE_Int(max_size, min_size, max_size),
					       SPA_PARAM_BUFFERS_stride, SPA_POD_Int(stride),
					       SPA_PARAM_BUFFERS_dataType, SPA_POD_CHOICE_FLAGS_Int(data_types));
	pw_stream_update_params(out->stream, params, 1);
}
