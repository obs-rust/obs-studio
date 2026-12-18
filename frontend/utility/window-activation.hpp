#pragma once

#include <QByteArray>
#include <utility>

/* Pending user activation, reserved before showing child dialogs. Tokens are
 * opaque, replace older tokens, and must never be printed in logs. */
class WindowActivationToken {
	QByteArray pending;

public:
	void Store(const QByteArray &token)
	{
		if (!token.isEmpty()) {
			pending = token;
		}
	}
	QByteArray Take() { return std::exchange(pending, {}); }
	static const char *LogLine(bool supplied)
	{
		return supplied ? "Wayland window activation: token supplied=yes"
				: "Wayland window activation: token supplied=no";
	}
};
