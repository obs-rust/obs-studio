/******************************************************************************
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

#pragma once

/* The logical size of a GPU resource for the source profiler's GPU memory
 * table (#6087): what the create arguments ask for, not what the driver
 * allocates. Pure arithmetic, so the C reference, the hybrid adapters and
 * the differential oracle share it. Saturates at UINT64_MAX. Matches
 * texture_bytes() in rust/obs-core/src/source_profiler.rs. */

#include <stdint.h>

static inline uint64_t gs_memory_add(uint64_t a, uint64_t b)
{
	return a > UINT64_MAX - b ? UINT64_MAX : a + b;
}

static inline uint64_t gs_memory_mul(uint64_t a, uint64_t b)
{
	return b && a > UINT64_MAX / b ? UINT64_MAX : a * b;
}

/* ceil(width * height * bits_per_pixel / 8) without overflow. */
static inline uint64_t gs_memory_level_bytes(uint64_t width, uint64_t height, uint32_t bits_per_pixel)
{
	const uint64_t px = width * height; /* both at most UINT32_MAX */
	const uint64_t whole = gs_memory_mul(px, bits_per_pixel / 8);
	const uint64_t rest = bits_per_pixel % 8;
	return gs_memory_add(whole, (px / 8) * rest + ((px % 8) * rest + 7) / 8);
}

/* The sum over `levels` mip levels (0 counts as 1), times `depth`. */
static inline uint64_t gs_memory_texture_bytes(uint32_t width, uint32_t height, uint32_t depth, uint32_t bits_per_pixel,
					       uint32_t levels)
{
	uint64_t w = width, h = height, layer = 0;

	if (!width || !height)
		return 0;
	if (!levels)
		levels = 1;

	for (uint32_t level = 0; level < levels; level++) {
		const uint64_t bytes = gs_memory_level_bytes(w, h, bits_per_pixel);
		if (w == 1 && h == 1) {
			/* The rest of the levels are 1x1 too. */
			layer = gs_memory_add(layer, gs_memory_mul(bytes, levels - level));
			break;
		}
		layer = gs_memory_add(layer, bytes);
		w = w / 2 ? w / 2 : 1;
		h = h / 2 ? h / 2 : 1;
	}
	return gs_memory_mul(layer, depth);
}
