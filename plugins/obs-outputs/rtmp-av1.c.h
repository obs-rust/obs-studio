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

#include "plugins/obs-outputs/build/obs-outputs-av1.pch.h"

/* Rust turns the OBUs into bytes in the hybrid build (rust/obs-outputs,
 * #7692), the original C in the C backend. */

/* If there is no record, `*header` stays as it is and the result is 0. */
size_t obs_parse_av1_header(uint8_t **header, const uint8_t *data, size_t size)
{
	const size_t capacity = size + OBS_OUTPUTS_CODEC_HEADER_OVERHEAD;
	uint8_t *record = bmalloc(capacity);
	size_t record_size = obs_outputs_av1_header(data, size, record, capacity);

	assert(record_size <= capacity);
	if (record_size)
		*header = record;
	else
		bfree(record);
	return record_size;
}

/* The new packet's data has its reference count in front
 * (obs_encoder_packet_release). */
void obs_parse_av1_packet(struct encoder_packet *av1_packet, const struct encoder_packet *src)
{
	const long ref = 1;
	const uint8_t *data = src->data;
	const size_t size = src->size;
	int32_t priority = src->priority;
	uint8_t *buffer = bmalloc(sizeof(ref) + size);

	memcpy(buffer, &ref, sizeof(ref));

	*av1_packet = *src;
	av1_packet->data = buffer + sizeof(ref);
	av1_packet->size = obs_outputs_av1_packet(data, size, &av1_packet->keyframe, &priority, av1_packet->data, size);
	av1_packet->priority = priority;
	av1_packet->drop_priority = priority;
	assert(av1_packet->size <= size);
}
