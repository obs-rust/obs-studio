#pragma once

#include "frontend/utility/DisplayIdentity.hpp"

inline void CheckForeignDisplay()
{
	using namespace DisplayIdentity;
	if (!IsForeign({Platform::Xcb, Session::Wayland, XServer::Other})) {
		qFatal("Wayland session with a foreign X server must be flagged");
	}
	if (IsForeign({Platform::Xcb, Session::Wayland, XServer::Xwayland}) ||
	    IsForeign({Platform::Xcb, Session::Other, XServer::Other}) ||
	    IsForeign({Platform::Wayland, Session::Wayland, XServer::Unknown}) ||
	    IsForeign({Platform::Xcb, Session::Wayland, XServer::Unknown})) {
		qFatal("Native desktop displays and unknown X servers must not be flagged");
	}
	for (auto platform : {Platform::Offscreen, Platform::Minimal}) {
		if (!IsForeign({platform, Session::Other, XServer::Unknown})) {
			qFatal("Headless QPA platforms must be flagged");
		}
	}
	const QString pattern = "%1 (display %2)";
	if (TrayTooltip("OBS Studio", ":77", pattern) != "OBS Studio (display :77)" ||
	    TrayTooltip("OBS Studio", "", pattern) != "OBS Studio" ||
	    TrayTooltip("OBS Studio", "offscreen", "%1 [affichage %2]") != "OBS Studio [affichage offscreen]") {
		qFatal("Tray tooltip must name the foreign display using the translated pattern");
	}
}
