/* frame-layout.c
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

#include "plugins/linux-pipewire/build/linux-pipewire-nix.pch.h"

bool obs_pw_frame_layout(struct obs_source_frame *frame, const struct spa_buffer *buffer,
			 const struct obs_pw_video_format *format)
{
	const struct obs_pipewire_frame shape = {
		.width = frame->width,
		.height = frame->height,
		.format = (int32_t)frame->format,
		.bpp = format->bpp,
		.v_before_u = format->spa_format == SPA_VIDEO_FORMAT_YV12,
	};
	const uint32_t n_blocks = SPA_MIN(buffer->n_datas, (uint32_t)OBS_PIPEWIRE_MAX_PLANES);
	struct obs_pipewire_block blocks[OBS_PIPEWIRE_MAX_PLANES] = {0};
	struct obs_pipewire_plane planes[OBS_PIPEWIRE_MAX_PLANES];

	/* The producer can write to a chunk at any time, so each value is read
	 * once, and what was checked is what is used. */
	for (uint32_t i = 0; i < n_blocks; i++) {
		const struct spa_data *d = &buffer->datas[i];

		blocks[i].maxsize = d->maxsize;
		blocks[i].has_data = d->data != NULL;
		blocks[i].has_chunk = d->chunk != NULL;
		if (d->chunk) {
			blocks[i].offset = d->chunk->offset;
			blocks[i].size = d->chunk->size;
			blocks[i].stride = d->chunk->stride;
		}
	}

	if (!obs_pipewire_frame_layout(&shape, blocks, n_blocks, planes))
		return false;

	for (uint32_t p = 0; p < OBS_PIPEWIRE_MAX_PLANES; p++) {
		if (p > 0 && planes[p].linesize == 0)
			continue;
		frame->data[p] = (uint8_t *)buffer->datas[planes[p].block].data + planes[p].offset;
		frame->linesize[p] = planes[p].linesize;
	}
	return true;
}
