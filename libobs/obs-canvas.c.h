/******************************************************************************
    Copyright (C) 2025 by Dennis Sädtler <saedtler@twitch.tv>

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

/* obs-canvas-rules.h copies the flags and limits it decides on. */
_Static_assert(OBS_CANVAS_RULES_MAIN == MAIN, "MAIN");
_Static_assert(OBS_CANVAS_RULES_ACTIVATE == ACTIVATE, "ACTIVATE");
_Static_assert(OBS_CANVAS_RULES_MIX_AUDIO == MIX_AUDIO, "MIX_AUDIO");
_Static_assert(OBS_CANVAS_RULES_SCENE_REF == SCENE_REF, "SCENE_REF");
_Static_assert(OBS_CANVAS_RULES_EPHEMERAL == EPHEMERAL, "EPHEMERAL");
_Static_assert((OBS_CANVAS_RULES_MAIN | OBS_CANVAS_RULES_ACTIVATE | OBS_CANVAS_RULES_MIX_AUDIO |
		OBS_CANVAS_RULES_SCENE_REF) == (MAIN | PROGRAM),
	       "MAIN | PROGRAM");
_Static_assert(OBS_CANVAS_RULES_FORMAT_NONE == VIDEO_FORMAT_NONE, "VIDEO_FORMAT_NONE");
_Static_assert(OBS_CANVAS_RULES_MAX_CHANNELS == MAX_CHANNELS, "MAX_CHANNELS");

/*** Reference Counting ***/

/*** Internal API ***/

/* Clear mixes attached to canvases, private ones included: those are only in
 * the UUID table, not in the name table that hh links (#7847). */
void obs_free_canvas_mixes(void)
{
	pthread_mutex_lock(&obs->data.canvases_mutex);
	struct obs_context_data *ctx, *tmp;
	HASH_ITER (hh_uuid, (struct obs_context_data *)obs->data.canvases, ctx, tmp) {
		obs_canvas_t *canvas = (obs_canvas_t *)ctx;
		obs_canvas_clear_mix(canvas);
	}
	pthread_mutex_unlock(&obs->data.canvases_mutex);
}
