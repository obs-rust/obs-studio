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

#include "libobs/build/libobs-ported-view.pch.h"

/* The C reference's channel and type accessors (#6149). The hybrid drops this
 * file: obs-core's view module owns the same fields in its ViewState behind
 * struct obs_view.state, and exports these hidden accessors over it. The C
 * reference keeps them in the struct's legacy fields, which the hybrid also
 * mirrors (obs-view-mirror.c) so a view with no state still works, so rolling
 * back to OBS_LIBOBS_BACKEND=C is byte-for-byte the old view. */

enum view_type obs_view_get_type(const struct obs_view *view)
{
	return view->type;
}

void obs_view_set_type(struct obs_view *view, enum view_type type)
{
	view->type = type;
}

obs_source_t *obs_view_channel(const struct obs_view *view, size_t channel)
{
	return view->channels[channel];
}

void obs_view_set_channel(struct obs_view *view, size_t channel, obs_source_t *source)
{
	view->channels[channel] = source;
}

void obs_view_clear_channels(struct obs_view *view)
{
	memset(view->channels, 0, sizeof(view->channels));
}

/* The C reference has no ViewState: view->state stays NULL and there is
 * nothing to free. The hybrid exports this over its state, and obs.c's
 * obs_main_view_free() calls it before the caller frees the view. */
void obs_view_state_free(struct obs_view *view)
{
	(void)view;
}
