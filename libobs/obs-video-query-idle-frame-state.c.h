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

#include "libobs/build/libobs.pch.h"

/* output_frames()'s snapshot of the display and callback state, taken before
 * mixes_mutex so displays_mutex is never nested inside it. *saw_display is
 * sticky: once a display was listed, the display lifecycle stays managed. */
struct obs_video_idle_frame_state obs_video_query_idle_frame_state(bool *saw_display)
{
	struct obs_video_idle_frame_state state = {0};

	if (obs->data.valid) {
		pthread_mutex_lock(&obs->data.displays_mutex);
		struct obs_display *display = obs->data.first_display;
		if (display && saw_display)
			*saw_display = true;
		while (display) {
			if (obs_display_enabled(display))
				state.enabled_displays++;
			display = display->next;
		}
		pthread_mutex_unlock(&obs->data.displays_mutex);

		state.display_managed = saw_display ? *saw_display : false;
	}

	pthread_mutex_lock(&obs->data.draw_callbacks_mutex);
	state.draw_callbacks = obs->data.draw_callbacks.num;
	state.rendered_callbacks = obs->data.rendered_callbacks.num;
	pthread_mutex_unlock(&obs->data.draw_callbacks_mutex);

	return state;
}
