#pragma once

#include <QByteArray>

/* Pending user activation, reserved before showing child dialogs. Tokens are
 * opaque, replace older tokens, and must never be printed in logs. */
class WindowActivationToken {
public:
	void Store(const QByteArray &) {}
	QByteArray Take() { return {}; }
	static const char *LogLine(bool supplied)
	{
		return supplied ? "Wayland window activation: token supplied=yes"
				: "Wayland window activation: token supplied=no";
	}
};
