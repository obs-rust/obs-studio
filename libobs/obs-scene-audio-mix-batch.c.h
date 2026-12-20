/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
                          Philippe Groarke <philippe.groarke@gmail.com>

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

#include "libobs/build/libobs-ported-scene-audio-mix.pch.h"

/* C reference for the batched multi-plane audio mix (ported to rust/obs-scene
 * audio_mix). Hybrid libobs drops this unity group and links the Rust shim. */

void obs_scene_audio_mix_planes(float *const *out_planes, const float *const *in_planes, size_t plane_count,
				const float *buf, size_t pos, size_t count, bool audio_is_duplicated)
{
	if (audio_is_duplicated || plane_count == 0 || count == 0 || !out_planes || !in_planes)
		return;

	if (buf) {
		for (size_t i = 0; i < plane_count; i++) {
			if (out_planes[i] && in_planes[i])
				obs_scene_audio_mix_with_buf(out_planes[i], in_planes[i], buf, pos, count);
		}
	} else {
		for (size_t i = 0; i < plane_count; i++) {
			if (out_planes[i] && in_planes[i])
				obs_scene_audio_mix_add(out_planes[i], in_planes[i], pos, count);
		}
	}
}
