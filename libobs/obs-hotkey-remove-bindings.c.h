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

/* Moved verbatim from obs-hotkey.c.h (#6991). */

/* Releases the pressed bindings of id one at a time. A release can run the
 * hotkey's callback, which may register hotkeys or load bindings and so grow,
 * move or shrink the bindings array: it is read again after each release,
 * from the start. A release clears its binding's pressed flag before the
 * callback runs, so this ends. */
static inline void release_bindings(obs_hotkey_id id)
{
	bool released;
	do {
		released = false;
		for (size_t i = 0; i < obs->hotkeys.bindings.num; i++) {
			obs_hotkey_binding_t *binding = &obs->hotkeys.bindings.array[i];
			if (binding->hotkey_id == id && binding->pressed) {
				obs_hotkey_binding_release(binding);
				released = true;
				break;
			}
		}
	} while (released);
}

/* Releases, then removes every binding of id in one pass with no callback
 * running, keeping the others in order (#6516). It used to find and erase
 * one binding at a time, a scan and a memmove each: quadratic in the number
 * of bindings, with the hotkey mutex held. It also erased by an index found
 * before the release, which a callback that loads bindings can move. */
static inline bool remove_bindings(obs_hotkey_id id)
{
	release_bindings(id);

	obs_hotkey_binding_t *bindings = obs->hotkeys.bindings.array;
	const size_t num = obs->hotkeys.bindings.num;
	size_t kept = 0;

	for (size_t i = 0; i < num; i++) {
		if (bindings[i].hotkey_id == id)
			continue;
		if (kept != i)
			bindings[kept] = bindings[i];
		kept++;
	}

	obs->hotkeys.bindings.num = kept;
	return kept != num;
}

bool obs_hotkey_seam_remove_bindings(obs_hotkey_id id)
{
	return remove_bindings(id);
}
