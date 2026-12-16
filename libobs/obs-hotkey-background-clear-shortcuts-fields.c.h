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

/* Private storage operations for the Rust shortcut clearing
 * (rust/obs-hotkey/src/ffi/background_clear_shortcuts.rs), on a background
 * the caller holds the hotkey mutex over. The shortcuts darray keeps its
 * layout and storage here. */
size_t obs_hotkey_background_clear_shortcuts_count(struct obs_hotkeys_background *background);
char *obs_hotkey_background_clear_shortcuts_trigger(struct obs_hotkeys_background *background, size_t index);
void obs_hotkey_background_clear_shortcuts_empty(struct obs_hotkeys_background *background);

size_t obs_hotkey_background_clear_shortcuts_count(struct obs_hotkeys_background *background)
{
	return background->shortcuts.num;
}

char *obs_hotkey_background_clear_shortcuts_trigger(struct obs_hotkeys_background *background, size_t index)
{
	return background->shortcuts.array[index].trigger;
}

void obs_hotkey_background_clear_shortcuts_empty(struct obs_hotkeys_background *background)
{
	da_resize(background->shortcuts, 0);
}
