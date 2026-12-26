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

#include "plugins/obs-outputs/build/obs-outputs-hevc.pch.h"

/* Rust turns the parameter sets into bytes in the hybrid build
 * (rust/obs-outputs, #7692), the original C in the C backend. */

/* If there is no record, `*header` stays as it is, but the result is the size
 * of the units with a 4-byte length each, as before the port. The outputs
 * check `*header`, not the size (#7862). */
size_t obs_parse_hevc_header(uint8_t **header, const uint8_t *data, size_t size)
{
	const size_t capacity = size + OBS_OUTPUTS_CODEC_HEADER_OVERHEAD;
	uint8_t *record = bmalloc(capacity);
	bool has_header;
	size_t record_size = obs_outputs_hevc_header(data, size, record, capacity, &has_header);

	if (has_header) {
		assert(record_size <= capacity);
		*header = record;
	} else {
		bfree(record);
	}
	return record_size;
}
