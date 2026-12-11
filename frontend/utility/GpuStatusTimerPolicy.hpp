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

/* When the status bar's 1 Hz GPU status timer should run (#6578).
 * Header-only and Qt-free so frontend/tests can check it without a
 * QApplication. */
namespace GpuStatusTimerPolicy {

constexpr int kSampleIntervalMs = 1000;

/* Interval in ms to arm the timer with, or 0 to stop it. */
inline int IntervalMs(bool available, bool statusBarVisible)
{
	(void)available;
	(void)statusBarVisible;
	return kSampleIntervalMs;
}

} // namespace GpuStatusTimerPolicy
