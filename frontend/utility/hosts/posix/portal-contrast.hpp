#pragma once

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>
#include <QString>
#include <QVariant>

/* Asks the desktop portal whether the user wants high contrast. Kept free of
 * OBS so that it can be tested against a fake portal
 * (obs-rust/obs-studio#7791). */

struct PortalContrast {
	bool enabled = false;
	/* Why there is no answer, for the log. */
	QString problem;
};

inline PortalContrast QueryPortalContrast(const QDBusConnection &bus, int limitMs)
{
	Q_UNUSED(limitMs);
	const QString service = QStringLiteral("org.freedesktop.portal.Desktop");
	const QString path = QStringLiteral("/org/freedesktop/portal/desktop");
	const QString settings = QStringLiteral("org.freedesktop.portal.Settings");

	QDBusMessage getVersion = QDBusMessage::createMethodCall(
		service, path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
	getVersion << settings << QStringLiteral("version");

	QDBusReply<QVariant> reply = bus.call(getVersion);
	if (!reply.isValid()) {
		return {false, QStringLiteral("Get on org.freedesktop.portal.Settings returned an invalid reply")};
	}

	/* NOTE: org.freedesktop.portal.Settings got its contrast settings after
	 * the ReadOne method. So assumes that if ReadOne is not available, contrast
	 * isn't available either. */
	if (uint32_t version = reply.value().toUInt() < 2) {
		return {false, QStringLiteral("org.freedesktop.portal.Settings version %1 does not support ReadOne")
				       .arg(version)};
	}

	/* NOTE: If contrast is not available if will return 0 (false). */
	QDBusMessage readContrast = QDBusMessage::createMethodCall(service, path, settings, QStringLiteral("ReadOne"));
	readContrast << QStringLiteral("org.freedesktop.appearance") << QStringLiteral("contrast");

	reply = bus.call(readContrast);
	if (!reply.isValid()) {
		return {false, QStringLiteral("ReadOne on org.freedesktop.portal.Settings returned an invalid reply")};
	}

	return {reply.value().toUInt() != 0, {}};
}
