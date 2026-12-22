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
/* When OBSBasic writes the scene collection after a change (#7457). Header-only
 * and Qt-free so frontend/tests can check it without a QApplication. Used on
 * the UI thread only. */
class ProjectSaveSchedule {
public:
	/* How long a save waits for more changes. */
	static constexpr int kDelayMs = 0;

	enum class Action {
		None,
		Save,
		/* Saving is disabled: start the timer again. */
		Wait,
	};

	/* A change to save. Returns whether to start the timer. */
	bool Request(bool savingDisabled)
	{
		if (savingDisabled) {
			return false;
		}
		pending = true;
		return true;
	}

	/* The timer fired. */
	Action Expired(bool savingDisabled)
	{
		if (savingDisabled || !pending) {
			return Action::None;
		}
		pending = false;
		return Action::Save;
	}

	/* Returns whether to save at once, which covers every change so far. The
	 * caller stops the timer. */
	bool SaveNow(bool savingDisabled)
	{
		if (savingDisabled) {
			return false;
		}
		pending = false;
		return true;
	}

private:
	bool pending = false;
};
