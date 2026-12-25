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

#include "plugins/obs-outputs/build/obs-outputs-mux-c-reference.pch.h"

/* The C backend's outputs-mux.h for AV1: the original rtmp-av1.c.h (#7692),
 * verbatim. The differential oracle uses the same file. */

#define obs_parse_av1_header outputs_mux_c_parse_av1_header
#define obs_parse_av1_packet outputs_mux_c_parse_av1_packet
size_t obs_parse_av1_header(uint8_t **header, const uint8_t *data, size_t size);
void obs_parse_av1_packet(struct encoder_packet *av1_packet, const struct encoder_packet *src);
#include "rust/obs-c-oracle/legacy/obs-outputs-rtmp-av1.inc"

size_t obs_outputs_av1_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity)
{
	uint8_t *header = NULL;
	size_t header_size = obs_parse_av1_header(&header, data, size);

	if (header_size && header_size <= capacity)
		memcpy(out, header, header_size);
	bfree(header);
	return header_size;
}

size_t obs_outputs_av1_packet(const uint8_t *data, size_t size, bool *keyframe, int32_t *priority, uint8_t *out,
			      size_t capacity)
{
	const struct encoder_packet packet = {
		.data = (uint8_t *)(uintptr_t)data,
		.size = size,
		.keyframe = *keyframe,
		.priority = *priority,
	};
	struct encoder_packet parsed;

	obs_parse_av1_packet(&parsed, &packet);
	*keyframe = parsed.keyframe;
	*priority = parsed.priority;
	if (parsed.size && parsed.size <= capacity)
		memcpy(out, parsed.data, parsed.size);
	bfree(parsed.data - sizeof(long)); /* its reference count is in front */
	return parsed.size;
}

#undef obs_parse_av1_header
#undef obs_parse_av1_packet
