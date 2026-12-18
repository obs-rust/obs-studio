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

inline bool IsForeign(const Input &)
{
	return false;
}

// The caller supplies the translated "%1 (display %2)" pattern.
inline QString TrayTooltip(const QString &title, const QString &, const QString &)
{
	return title;
}
} // namespace DisplayIdentity
