#pragma once

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDeadlineTimer>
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

/* Waits at most limitMs for both of its calls together. A portal that does not
 * answer in time counts as no high contrast. */
inline PortalContrast QueryPortalContrast(const QDBusConnection &bus, int limitMs)
{
	const QString service = QStringLiteral("org.freedesktop.portal.Desktop");
	const QString path = QStringLiteral("/org/freedesktop/portal/desktop");
	const QString settings = QStringLiteral("org.freedesktop.portal.Settings");
	const QDeadlineTimer deadline(limitMs);

	const auto call = [&](const QDBusMessage &message) {
		/* 0 and less have other meanings for D-Bus. */
		const int leftMs = qMax(1, static_cast<int>(deadline.remainingTime()));
		return QDBusReply<QVariant>(bus.call(message, QDBus::Block, leftMs));
	};
	const auto problem = [&](const QString &method, const QDBusError &error) {
		switch (error.type()) {
		case QDBusError::NoReply:
		case QDBusError::Timeout:
		case QDBusError::TimedOut:
			return QStringLiteral("The desktop portal did not answer within %1 ms (%2 on %3)")
				.arg(limitMs)
				.arg(method, settings);
		default:
			return QStringLiteral("%1 on %2 returned an invalid reply: %3")
				.arg(method, settings, error.message());
		}
	};

	QDBusMessage getVersion = QDBusMessage::createMethodCall(
		service, path, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
	getVersion << settings << QStringLiteral("version");

	QDBusReply<QVariant> reply = call(getVersion);
	if (!reply.isValid()) {
		return {false, problem(QStringLiteral("Get"), reply.error())};
	}

	/* NOTE: org.freedesktop.portal.Settings got its contrast settings after
	 * the ReadOne method. So assumes that if ReadOne is not available, contrast
	 * isn't available either. */
	const uint32_t version = reply.value().toUInt();
	if (version < 2) {
		return {false, QStringLiteral("%1 version %2 does not support ReadOne").arg(settings).arg(version)};
	}

	/* NOTE: If contrast is not available if will return 0 (false). */
	QDBusMessage readContrast = QDBusMessage::createMethodCall(service, path, settings, QStringLiteral("ReadOne"));
	readContrast << QStringLiteral("org.freedesktop.appearance") << QStringLiteral("contrast");

	reply = call(readContrast);
	if (!reply.isValid()) {
		return {false, problem(QStringLiteral("ReadOne"), reply.error())};
	}

	return {reply.value().toUInt() != 0, {}};
}
