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

/* The C backend's outputs-mux.h for HEVC: the original rtmp-hevc.c.h (#7692),
 * verbatim. The differential oracle uses the same file. */

#ifdef ENABLE_HEVC

#define obs_parse_hevc_header outputs_mux_c_parse_hevc_header
#define ff_nal_unit_extract_rbsp outputs_mux_c_nal_unit_extract_rbsp
size_t obs_parse_hevc_header(uint8_t **header, const uint8_t *data, size_t size);
#include "rust/obs-c-oracle/legacy/obs-outputs-rtmp-hevc.inc"

size_t obs_outputs_hevc_header(const uint8_t *data, size_t size, uint8_t *out, size_t capacity, bool *has_header)
{
	uint8_t *header = NULL;
	size_t header_size = obs_parse_hevc_header(&header, data, size);

	*has_header = header != NULL;
	if (header && header_size && header_size <= capacity)
		memcpy(out, header, header_size);
	bfree(header);
	return header_size;
}

#undef obs_parse_hevc_header
#undef ff_nal_unit_extract_rbsp

#endif
