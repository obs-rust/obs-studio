#pragma once

/* The taskbar overlay's COM calls and icon handoff on Windows (#7872).
 *
 * This is Qt-free so frontend/tests can exercise every return path with a
 * fake COM object. RED stub for issue #7872: it does nothing yet. */

namespace TaskbarOverlay {

enum class Status {
	Inactive,
	Active,
	Paused,
};

template<typename Icon> struct IconResult {
	bool ok;
	Icon icon;
};

template<typename Interface, typename Window, typename Create, typename ConvertIcon, typename DestroyIcon>
bool Apply(Status, Window, Create, ConvertIcon, DestroyIcon)
{
	return false;
}

} // namespace TaskbarOverlay
