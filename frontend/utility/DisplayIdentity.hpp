#pragma once

#include <QString>

namespace DisplayIdentity {
enum class Platform { Xcb, Wayland, Offscreen, Minimal, Other };
enum class Session { Wayland, Other };
enum class XServer { Xwayland, Other, Unknown };

struct Input {
	Platform platform;
	Session session;
	XServer xServer;
};

inline bool IsForeign(const Input &input)
{
	return input.platform == Platform::Offscreen || input.platform == Platform::Minimal ||
	       (input.session == Session::Wayland && input.platform == Platform::Xcb &&
		input.xServer == XServer::Other);
}

// The caller supplies the translated "%1 (display %2)" pattern.
inline QString TrayTooltip(const QString &title, const QString &display, const QString &pattern)
{
	return display.isEmpty() ? title : pattern.arg(title, display);
}
} // namespace DisplayIdentity
