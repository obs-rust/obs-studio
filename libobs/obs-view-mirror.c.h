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

/* struct obs_view's legacy channels and type as a compatibility mirror
 * (#6149). The hybrid keeps them in the Rust-owned ViewState behind the
 * appended state slot, but the fields stay in the struct: a view with no state
 * -- a stack or foreign view built by a test, or a view before obs_view_init
 * and after obs_view_free -- still reads and writes what it always did. The
 * hybrid's accessors (obs-core's view module) write both stores and fall back
 * to these fields when the state is NULL; the C reference is its own store and
 * never calls these helpers.
 *
 * This is the one shared file that touches the fields, which is why
 * ci/test_view_field_access.py allows them here and only here; the unchanged
 * cmocka tests that build state-less views are its compatibility proof. Each
 * helper does one step on the struct and nothing else. */

enum view_type obs_view_mirror_type(const struct obs_view *view)
{
	return view->type;
}

void obs_view_mirror_set_type(struct obs_view *view, enum view_type type)
{
	view->type = type;
}

obs_source_t *obs_view_mirror_channel(const struct obs_view *view, size_t channel)
{
	return view->channels[channel];
}

void obs_view_mirror_set_channel(struct obs_view *view, size_t channel, obs_source_t *source)
{
	view->channels[channel] = source;
}

void obs_view_mirror_clear_channels(struct obs_view *view)
{
	memset(view->channels, 0, sizeof(view->channels));
}
