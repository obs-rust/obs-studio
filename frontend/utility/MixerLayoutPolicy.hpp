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

#include <cstddef>
#include <cstdint>
#include <vector>

/* Dirty check for AudioMixer::updateVolumeLayouts (#6578). Every queued layout
 * update used to re-insert every VolumeControl, reset tab order and repaint the
 * mixer, even when sources only re-announced the same state. The mixer builds a
 * snapshot of everything the layout reads and skips the widget work when it is
 * unchanged. Header-only and Qt-free so frontend/tests can check it. */
namespace MixerLayoutPolicy {

struct Entry {
	const void *control = nullptr; /* VolumeControl identity */
	int sortingWeight = 0;
	std::uint32_t statusBits = 0; /* preview/global/pinned/hidden/active/locked */
	std::size_t nameHash = 0;

	bool operator==(const Entry &o) const
	{
		return control == o.control && sortingWeight == o.sortingWeight && statusBits == o.statusBits &&
		       nameHash == o.nameHash;
	}
};

struct Snapshot {
	bool valid = false;
	bool vertical = false;
	std::uint32_t flags = 0; /* showHidden/showInactive/keep*Last/layout orientation */
	std::vector<Entry> entries;
};

/* True when the layout must be rebuilt: no previous snapshot, or anything the
 * layout reads (orientation, flags, order, status, names) differs. */
inline bool NeedsRelayout(const Snapshot &previous, const Snapshot &next)
{
	if (!previous.valid || !next.valid) {
		return true;
	}
	return previous.vertical != next.vertical || previous.flags != next.flags || previous.entries != next.entries;
}

} // namespace MixerLayoutPolicy
