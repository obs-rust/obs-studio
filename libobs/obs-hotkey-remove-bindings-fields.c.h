/******************************************************************************
    Copyright (C) 2014-2015 by Ruwen Hahn <palana@stunned.de>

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

/* Private storage operations for the Rust binding removal
 * (rust/obs-hotkey/src/ffi/remove_bindings.rs), with the hotkey mutex held.
 * The bindings array keeps its layout here and is reached by index: a release
 * runs the hotkey's callback, which may grow, move or shrink it. */
size_t obs_hotkey_remove_bindings_count(void);
obs_hotkey_id obs_hotkey_remove_bindings_id(size_t index);
bool obs_hotkey_remove_bindings_pressed(size_t index);
void obs_hotkey_remove_bindings_release(size_t index);
void obs_hotkey_remove_bindings_move(size_t from, size_t to);
void obs_hotkey_remove_bindings_truncate(size_t len);

size_t obs_hotkey_remove_bindings_count(void)
{
	return obs->hotkeys.bindings.num;
}

obs_hotkey_id obs_hotkey_remove_bindings_id(size_t index)
{
	return obs->hotkeys.bindings.array[index].hotkey_id;
}

bool obs_hotkey_remove_bindings_pressed(size_t index)
{
	return obs->hotkeys.bindings.array[index].pressed;
}

void obs_hotkey_remove_bindings_release(size_t index)
{
	obs_hotkey_binding_release(&obs->hotkeys.bindings.array[index]);
}

void obs_hotkey_remove_bindings_move(size_t from, size_t to)
{
	obs->hotkeys.bindings.array[to] = obs->hotkeys.bindings.array[from];
}

void obs_hotkey_remove_bindings_truncate(size_t len)
{
	obs->hotkeys.bindings.num = len;
}
