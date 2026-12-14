/******************************************************************************
    Copyright (C) 2026 by OBS Project Contributors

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

namespace SettingsTabPolicy {

enum class Tab : uint8_t {
	General = 0,
	Appearance = 1,
	Stream = 2,
	Output = 3,
	Audio = 4,
	Video = 5,
	Hotkeys = 6,
	Accessibility = 7,
	Advanced = 8,
	Count = 9,
};

constexpr size_t kTabCount = static_cast<size_t>(Tab::Count);

constexpr uint32_t Bit(Tab tab) noexcept
{
	return (static_cast<uint8_t>(tab) < kTabCount) ? (uint32_t{1} << static_cast<uint8_t>(tab)) : 0u;
}

constexpr uint32_t BitForPageIndex(int pageIndex) noexcept
{
	return (pageIndex >= 0 && pageIndex < static_cast<int>(kTabCount))
		       ? (uint32_t{1} << static_cast<uint8_t>(pageIndex))
		       : 0u;
}

constexpr uint32_t kAllTabsMask = (uint32_t{1} << kTabCount) - 1u;

/* Baseline (RED): eager initialization hydrates all tabs on Settings open
 * and has no initialized-bitmask guard for SaveSettings or close checks. */
constexpr uint32_t kInitialTabsMask = kAllTabsMask;

struct TabInitState {
	uint32_t initializedMask = kAllTabsMask;

	constexpr bool IsInitialized(Tab tab) const noexcept { return (initializedMask & Bit(tab)) != 0u; }

	constexpr bool IsPageInitialized(int pageIndex) const noexcept
	{
		return (initializedMask & BitForPageIndex(pageIndex)) != 0u;
	}

	constexpr void MarkInitialized(Tab tab) noexcept { initializedMask |= Bit(tab); }

	constexpr void MarkPageInitialized(int pageIndex) noexcept { initializedMask |= BitForPageIndex(pageIndex); }

	constexpr bool TryBeginInit(Tab tab) noexcept
	{
		const uint32_t bit = Bit(tab);
		if (bit == 0u) {
			return false;
		}
		initializedMask |= bit;
		return true;
	}

	constexpr bool ShouldSave(Tab, bool changed) const noexcept { return changed; }

	constexpr bool ShouldReload(Tab, bool changedOnly, bool changed) const noexcept
	{
		return !changedOnly || changed;
	}

	constexpr bool ShouldValidateOutputOnClose() const noexcept { return true; }
	constexpr bool ShouldUpdateYouTubeDock() const noexcept { return true; }
	constexpr bool ShouldRestoreThemeOnDiscard() const noexcept { return true; }
	constexpr bool ShouldCheckLangRestart() const noexcept { return true; }
	constexpr bool ShouldCheckAudioRestart() const noexcept { return true; }
	constexpr bool ShouldCheckBrowserHWAccelRestart() const noexcept { return true; }
	constexpr bool ShouldHandleAudioSourceReload() const noexcept { return true; }
	constexpr bool ShouldHandleHotkeyReload() const noexcept { return true; }

	constexpr size_t InitializedCount() const noexcept
	{
		size_t count = 0;
		for (size_t i = 0; i < kTabCount; ++i) {
			if ((initializedMask & (uint32_t{1} << i)) != 0u) {
				++count;
			}
		}
		return count;
	}
};

} // namespace SettingsTabPolicy
