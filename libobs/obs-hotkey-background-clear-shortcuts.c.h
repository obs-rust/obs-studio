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
/* Moved verbatim from obs-hotkey.c.h (#7011). */

void obs_hotkeys_background_clear_shortcuts(struct obs_hotkeys_background *background)
{
	for (size_t i = 0; i < background->shortcuts.num; i++)
		bfree(background->shortcuts.array[i].trigger);
	da_resize(background->shortcuts, 0);
}
