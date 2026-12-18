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

/* Exposure/occlusion pause policy for OBSQTDisplay (#6578).
 *
 * Combines:
 *  - logical user/application enabled state (either via explicit
 *    SetRequestedEnabled() or synchronized from direct obs_display_set_enabled
 *    callers such as OBSBasic::EnablePreviewDisplay),
 *  - widget/window visibility (visible, exposed, !minimized),
 *  - underlying obs_display_t existence.
 *
 * When a display window is unexposed, hidden, or minimized, EffectiveEnabled()
 * drops to false so the OBS swapchain stops rendering; when exposed again, it
 * resumes if and only if logically enabled. An explicit user disable is never
 * overridden by visibility transitions.
 *
 * Header-only and Qt-free so frontend/tests can verify every transition. */
enum class DisplayEnableAction {
	None,
	Enable,
	Disable,
};

class DisplayVisibilityPolicy {
	bool hasDisplay = false;
	bool requestedEnabled = true;
	bool hasExplicitRequest = false;
	bool visible = false;
	bool exposed = false;
	bool minimized = false;
	bool appliedEnabled = false;
	bool pausedByVisibility = false;

	DisplayEnableAction Reconcile()
	{
		if (!hasDisplay) {
			pausedByVisibility = false;
			return DisplayEnableAction::None;
		}

		const bool want = EffectiveEnabled();
		pausedByVisibility = requestedEnabled && !want;
		if (want == appliedEnabled) {
			return DisplayEnableAction::None;
		}

		appliedEnabled = want;
		return want ? DisplayEnableAction::Enable : DisplayEnableAction::Disable;
	}

	void SyncExternalEnabled(bool currentObsEnabled)
	{
		if (!hasDisplay) {
			return;
		}

		if (currentObsEnabled != appliedEnabled) {
			requestedEnabled = currentObsEnabled;
			appliedEnabled = currentObsEnabled;
			pausedByVisibility = false;
		}
	}

public:
	bool HasDisplay() const { return hasDisplay; }
	bool IsRequestedEnabled() const { return requestedEnabled; }
	bool IsPausedByVisibility() const { return pausedByVisibility; }
	bool IsVisible() const { return visible; }
	bool IsExposed() const { return exposed; }
	bool IsMinimized() const { return minimized; }

	bool EffectiveEnabled() const { return hasDisplay && requestedEnabled && visible && exposed && !minimized; }

	DisplayEnableAction OnDisplayCreated(bool initialObsEnabled, bool isVisible, bool isExposed, bool isMinimized)
	{
		hasDisplay = true;
		visible = isVisible;
		exposed = isExposed;
		minimized = isMinimized;
		appliedEnabled = initialObsEnabled;
		pausedByVisibility = false;

		if (!hasExplicitRequest) {
			requestedEnabled = initialObsEnabled;
		}

		return Reconcile();
	}

	void OnDisplayDestroyed()
	{
		hasDisplay = false;
		appliedEnabled = false;
		pausedByVisibility = false;
	}

	DisplayEnableAction SetRequestedEnabled(bool enable)
	{
		hasExplicitRequest = true;
		requestedEnabled = enable;
		return Reconcile();
	}

	DisplayEnableAction UpdateVisibility(bool isVisible, bool isExposed, bool isMinimized, bool currentObsEnabled)
	{
		SyncExternalEnabled(currentObsEnabled);
		visible = isVisible;
		exposed = isExposed;
		minimized = isMinimized;
		return Reconcile();
	}

	DisplayEnableAction SetExposed(bool isExposed, bool currentObsEnabled)
	{
		return UpdateVisibility(visible, isExposed, minimized, currentObsEnabled);
	}

	DisplayEnableAction SetVisible(bool isVisible, bool currentObsEnabled)
	{
		return UpdateVisibility(isVisible, exposed, minimized, currentObsEnabled);
	}

	DisplayEnableAction SetMinimized(bool isMinimized, bool currentObsEnabled)
	{
		return UpdateVisibility(visible, exposed, isMinimized, currentObsEnabled);
	}
};
