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

/* Lazy initialization: only the initially visible General tab is hydrated when
 * Settings opens. Non-General tabs initialize on first visit or on-demand
 * cross-tab dependency. */
constexpr uint32_t kInitialTabsMask = Bit(Tab::General);

/* Sets a dialog's `loading` flag while one tab hydrates and restores the
 * previous value afterwards, so nested hydration keeps the outer state. */
class ScopedLoading {
public:
	explicit ScopedLoading(bool &flag) noexcept : flag_(flag), previous_(flag) { flag_ = true; }
	~ScopedLoading() { flag_ = previous_; }
	ScopedLoading(const ScopedLoading &) = delete;
	ScopedLoading &operator=(const ScopedLoading &) = delete;

private:
	bool &flag_;
	bool previous_;
};

/* Opening Settings: hydrates the tabs in kInitialTabsMask through
 * `ensurePage(pageIndex)`, then ends the dialog's initial load. `loading`
 * starts true and the page list ignores clicks while it is set, so leaving
 * it set kept every tab but General from initializing (#6948). */
template<typename EnsurePage> void OpenInitialTabs(bool &loading, EnsurePage &&ensurePage)
{
	for (size_t i = 0; i < kTabCount; ++i) {
		if ((kInitialTabsMask & (uint32_t{1} << i)) != 0u) {
			ensurePage(static_cast<int>(i));
		}
	}
	loading = false;
}

struct TabInitState {
	uint32_t initializedMask = 0u;

	constexpr bool IsInitialized(Tab tab) const noexcept { return (initializedMask & Bit(tab)) != 0u; }

	constexpr bool IsPageInitialized(int pageIndex) const noexcept
	{
		return (initializedMask & BitForPageIndex(pageIndex)) != 0u;
	}

	constexpr void MarkInitialized(Tab tab) noexcept { initializedMask |= Bit(tab); }

	constexpr void MarkPageInitialized(int pageIndex) noexcept { initializedMask |= BitForPageIndex(pageIndex); }

	/* Returns true once on the first initialization of `tab`. */
	constexpr bool TryBeginInit(Tab tab) noexcept
	{
		const uint32_t bit = Bit(tab);
		if (bit == 0u || (initializedMask & bit) != 0u) {
			return false;
		}
		initializedMask |= bit;
		return true;
	}

	/* SaveSettings() must never read uninitialized widgets or overwrite config
	 * for unvisited tabs. */
	constexpr bool ShouldSave(Tab tab, bool changed) const noexcept { return changed && IsInitialized(tab); }

	/* LoadSettings() reloads only already-initialized tabs (and only dirty ones
	 * when changedOnly is true), never eagerly hydrating unvisited tabs. */
	constexpr bool ShouldReload(Tab tab, bool changedOnly, bool changed) const noexcept
	{
		if (!IsInitialized(tab)) {
			return false;
		}
		return !changedOnly || changed;
	}

	constexpr bool ShouldValidateOutputOnClose() const noexcept { return IsInitialized(Tab::Output); }
	constexpr bool ShouldUpdateYouTubeDock() const noexcept { return IsInitialized(Tab::Stream); }
	constexpr bool ShouldRestoreThemeOnDiscard() const noexcept { return IsInitialized(Tab::Appearance); }
	constexpr bool ShouldCheckLangRestart() const noexcept { return IsInitialized(Tab::General); }
	constexpr bool ShouldCheckAudioRestart() const noexcept { return IsInitialized(Tab::Audio); }
	constexpr bool ShouldCheckBrowserHWAccelRestart() const noexcept { return IsInitialized(Tab::Advanced); }
	constexpr bool ShouldHandleAudioSourceReload() const noexcept { return IsInitialized(Tab::Audio); }
	constexpr bool ShouldHandleHotkeyReload() const noexcept { return IsInitialized(Tab::Hotkeys); }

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
