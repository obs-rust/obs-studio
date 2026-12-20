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

/* The hotkey pair call wrapper: calls one half's func with the pair's id (the
 * pair is snapshotted first, because the func may unregister the pair and free
 * it, #6517), then reports whether the pair is still live. It reaches the
 * pair only through obs_hotkey_pair_call_fields() and
 * obs_hotkey_seam_find_pair() (obs-hotkey-seam.h). Declared in
 * obs-internal.h. Ported to rust/obs-hotkey (pair): the hybrid libobs drops
 * this file. */

bool obs_hotkey_pair_call_func(obs_hotkey_pair_t *pair, size_t half, obs_hotkey_t *hotkey, bool pressed)
{
	obs_hotkey_pair_id pair_id = pair->pair_id;
	bool acted = pair->func[half](pair->data[half], pair_id, hotkey, pressed);
	if (!acted)
		return false;

	/* The func may have unregistered this pair, directly or by releasing
	 * its owner, which freed it. The latch callers write into the pair
	 * only on true, so report false for a pair that is gone (#6517). Pair
	 * ids are never reused. */
	obs_hotkey_pair_t *live;
	live = obs_hotkey_seam_find_pair(pair_id);
	return live != NULL;
}
