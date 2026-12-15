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

#include "libobs/build/libobs-ported-scene-audio-window.pch.h"

/* C reference for the batched audio window decisions (ported to rust/obs-scene
 * audio_window). Hybrid libobs drops this unity group and links the Rust shims. */

void obs_scene_audio_window_pick_batch(const struct obs_scene_audio_window_pick_input *inputs, int *children_out,
				       size_t count)
{
	if (!inputs || !children_out)
		return;

	for (size_t i = 0; i < count; i++) {
		children_out[i] = (int)obs_scene_audio_window_pick(inputs[i].visible, inputs[i].show_active,
								   inputs[i].hide_active);
	}
}

void obs_scene_audio_window_counts_batch(const struct obs_scene_audio_window_count_input *inputs, bool *counts_out,
					 size_t count)
{
	if (!inputs || !counts_out)
		return;

	for (size_t i = 0; i < count; i++) {
		counts_out[i] =
			obs_scene_audio_window_counts(inputs[i].pending, inputs[i].visible, inputs[i].hide_active);
	}
}

uint64_t obs_scene_audio_window_earliest_batch(uint64_t timestamp, const uint64_t *source_ts, size_t count,
					       bool *silent_out)
{
	if (source_ts) {
		for (size_t i = 0; i < count; i++)
			timestamp = obs_scene_audio_window_earliest(timestamp, source_ts[i]);
	}

	if (silent_out)
		*silent_out = obs_scene_audio_window_silent(timestamp);

	return timestamp;
}

struct obs_scene_audio_window obs_scene_audio_window_item_mix(bool pending, uint64_t source_ts, uint64_t timestamp,
							      size_t sample_rate, bool apply_buf, bool visible,
							      bool hide_active)
{
	struct obs_scene_audio_window window =
		obs_scene_audio_window_frames(pending, source_ts, timestamp, sample_rate);
	if (!window.mix)
		return window;

	if (!obs_scene_audio_window_mixes(apply_buf, visible, hide_active)) {
		window.mix = false;
		window.pos = 0;
		window.count = 0;
	}

	return window;
}
