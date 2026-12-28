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
 *    observed) with zero displays currently enabled;
 *  - or, for a canvas mix (any mix but the main canvas's, #7455), a display
 *    lifecycle is active and nothing asked for its texture through
 *    obs_render_canvas_texture*() since its last frame, which is what a
 *    hidden companion-canvas dock leaves behind.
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
	/* The mix is not the main canvas's: its texture is read only by
	 * obs_render_canvas_texture*() and its own outputs (#7455). */
	bool canvas_mix;
	/* obs_render_canvas_texture*() asked for this mix's texture since its
	 * last frame. Read only for a canvas mix. */
	bool texture_requested;
};

/* Defined in obs-video-idle-skip.c.h (#7288). Hidden in libobs: not EXPORT. */
bool obs_video_can_skip_idle_render(const struct obs_video_idle_skip_input *in);

/* What query_idle_frame_state() saw this graphics tick, before
 * output_frames() takes mixes_mutex: the display lifecycle, the enabled
 * displays and the main draw and rendered callbacks (#7439). */
struct obs_video_idle_frame_state {
	bool display_managed;
	size_t enabled_displays;
	size_t draw_callbacks;
	size_t rendered_callbacks;
};

/* Defined in obs-video-query-idle-frame-state.c.h (#7439). Hidden in libobs:
 * not EXPORT. */
struct obs_video_idle_frame_state obs_video_query_idle_frame_state(bool *saw_display);
