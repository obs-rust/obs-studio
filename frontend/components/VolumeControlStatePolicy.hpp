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

#include <cstdint>

/* Dirty-check and hidden-skip policy for VolumeControl (#6578).
 *
 * VolumeControl::updateCategoryLabel() used to toggle five QSS classes, set
 * label text, repolish categoryLabel + volumeMeter, and force a VolumeMeter
 * background cache redraw on every control during scene switches — including
 * unchanged and hidden controls. VolumeControl::processMixerState() also
 * repolished muteButton and monitorButton even when mute/monitor/unassigned
 * state did not change (e.g. on source activate/deactivate).
 *
 * Header-only and Qt-free so frontend/tests can verify every transition. */
namespace VolumeControlPolicy {

enum class CategoryUpdateAction {
	SkipUnchanged,
	DeferHidden,
	Apply,
};

struct CategoryState {
	/* Active (1<<0), Global (1<<2), Pinned (1<<3), Hidden (1<<4),
	 * Unassigned (1<<5), Preview (1<<6). Locked (1<<1) does not affect
	 * category label text or QSS classes. */
	static constexpr std::uint32_t kCategoryStatusMask = (1u << 0) | (1u << 2) | (1u << 3) | (1u << 4) | (1u << 5) |
							     (1u << 6);

	bool applied = false;
	std::uint32_t lastCategoryBits = 0;

	CategoryUpdateAction Evaluate(std::uint32_t rawStatusBits, bool isVisible)
	{
		if (!isVisible) {
			return CategoryUpdateAction::DeferHidden;
		}

		const std::uint32_t masked = rawStatusBits & kCategoryStatusMask;
		if (applied && masked == lastCategoryBits) {
			return CategoryUpdateAction::SkipUnchanged;
		}

		lastCategoryBits = masked;
		applied = true;
		return CategoryUpdateAction::Apply;
	}

	void Invalidate() { applied = false; }
};

struct ButtonsState {
	bool applied = false;
	bool showAsMuted = false;
	bool showAsMonitored = false;
	bool showWarningIcon = false;

	bool NeedsUpdate(bool muted, bool monitored, bool warning) const
	{
		return !applied || showAsMuted != muted || showAsMonitored != monitored || showWarningIcon != warning;
	}

	void Commit(bool muted, bool monitored, bool warning)
	{
		applied = true;
		showAsMuted = muted;
		showAsMonitored = monitored;
		showWarningIcon = warning;
	}
};

} // namespace VolumeControlPolicy
