/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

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

#include <stdbool.h>
#include <stddef.h>

/* Pure decision input for skipping idle full-canvas GPU rendering in
 * output_frame() (libobs/obs-video.c.h).
 *
 * Skipping render_main_texture() + gs_begin_scene()/gs_end_scene() + gs_flush()
 * is safe ONLY when ALL of the following hold simultaneously:
 *  - neither raw video outputs nor GPU encoders are active on this mix;
 *  - zero main draw callbacks and zero main rendered callbacks are registered;
 *  - zero pending GPU-encode frame posts wait to be flushed/signaled;
 *  - and either the mix is an encoder-only mix (no canvas/display readers)
 *    or a display lifecycle is active (at least one obs_display has been
 *    observed) with zero displays currently enabled.
 *
 * Headless callers that never create an obs_display (including libobs unit
 * tests polling obs_get_main_texture() / obs_render_main_texture() directly)
 * keep display_managed == false and continue rendering every tick. */
struct obs_video_idle_skip_input {
	bool raw_active;
	bool gpu_active;
	bool display_managed;
	size_t enabled_displays;
	size_t draw_callbacks;
	size_t rendered_callbacks;
	size_t pending_frames;
	bool encoder_only_mix;
};

static inline bool obs_video_can_skip_idle_render(const struct obs_video_idle_skip_input *in)
{
	if (!in)
		return false;
	if (in->raw_active || in->gpu_active)
		return false;
	if (in->draw_callbacks > 0 || in->rendered_callbacks > 0)
		return false;
	if (in->pending_frames > 0)
		return false;
	if (in->encoder_only_mix)
		return true;
	if (!in->display_managed)
		return false;
	return in->enabled_displays == 0;
}
