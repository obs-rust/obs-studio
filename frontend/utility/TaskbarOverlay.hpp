#pragma once

/* The taskbar overlay's COM calls and icon handoff on Windows (#7872).
 *
 * Qt-free so frontend/tests can exercise every return path with a fake COM
 * object and a release counter. Create returns true and stores one owned
 * reference in *out, or returns false with no object. ConvertIcon returns
 * ok=false when converting a non-null icon failed (the overlay is left
 * unchanged), or ok=true with a null icon to clear it. */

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
bool Apply(Status status, Window window, Create create, ConvertIcon convertIcon, DestroyIcon destroyIcon)
{
	Interface *taskbarIcon = nullptr;
	if (!create(&taskbarIcon) || !taskbarIcon) {
		return false;
	}

	struct ReleaseOnce {
		Interface *object;
		explicit ReleaseOnce(Interface *object) : object(object) {}
		~ReleaseOnce() { object->Release(); }
	};
	const ReleaseOnce release{taskbarIcon};

	if (taskbarIcon->HrInit() < 0) {
		return false;
	}

	if (status == Status::Inactive) {
		taskbarIcon->SetOverlayIcon(window, nullptr, nullptr);
		return true;
	}

	const auto converted = convertIcon(status);
	if (!converted.ok) {
		return false;
	}

	if (converted.icon) {
		taskbarIcon->SetOverlayIcon(window, converted.icon, nullptr);
		destroyIcon(converted.icon);
	} else {
		taskbarIcon->SetOverlayIcon(window, nullptr, nullptr);
	}
	return true;
}

} // namespace TaskbarOverlay
