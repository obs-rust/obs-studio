#pragma once

#include "../utility/InstanceActivation.hpp"
#include <QElapsedTimer>
#include <QEventLoop>
#include <QLocalServer>
#include <QProcess>
#include <QTemporaryDir>
#include <QThread>
#include <QTimer>
#include <QWidget>

inline int activationClient(const QStringList &args)
{
	if (!args.contains("--activation-client")) {
		return -1;
	}
	return obs::activation::activate(args.last(), obs::activation::request("wayland-token\n☃", "startup-id")) ? 0
														  : 1;
}

inline void testInstanceActivation()
{
	using namespace obs::activation;
	QTemporaryDir dir;
	CHECK(dir.isValid());
	const auto name = serverName(dir.path(), "user-a");
	CHECK(!name.isEmpty());
	CHECK(name == serverName(dir.path() + "/.", "user-a"));
	CHECK(name != serverName(dir.path(), "user-b"));
	CHECK(name != serverName(dir.path() + "/portable", "user-a"));
	const auto message = request("token\nwith unicode ☃", "startup-id");
	CHECK(message["version"].toInt() == 1);
	CHECK(message["command"].toString() == "activate");
	CHECK(message["xdg_activation_token"].toString() == "token\nwith unicode ☃");
	CHECK(message["desktop_startup_id"].toString() == "startup-id");
	CHECK(validRequest(message));
	CHECK(!validRequest({{"version", 2}, {"command", "activate"}}));
	CHECK(!activate(name, request(QString(20000, 'x'), ""), 30));
	CHECK(!activate(name, message, 30)); // No listener: use the fallback dialog.

	QWidget window;
	window.hide();
	bool delivered = false;
	Server server;
	CHECK(server.listen(
		name, dir.path(),
		[&](const QJsonObject &received) {
			CHECK(QThread::currentThread() == qApp->thread());
			CHECK(received == request("wayland-token\n☃", "startup-id"));
			delivered = true;
			window.show();
			window.raise();
			window.activateWindow();
			return true;
		},
		"wayland-test"));
	const auto info = runningInfo(dir.path(), name);
	CHECK(info["pid"].toInteger() == QCoreApplication::applicationPid());
	CHECK(info["display"].toString() == "wayland-test");
	Server duplicate;
	CHECK(!duplicate.listen(name, dir.path(), [](const QJsonObject &) { return true; }));
	QProcess child;
	QEventLoop loop;
	QObject::connect(&child, &QProcess::finished, &loop, &QEventLoop::quit);
	QTimer::singleShot(5000, &loop, &QEventLoop::quit);
	child.start(QCoreApplication::applicationFilePath(), {"--activation-client", name});
	loop.exec();
	CHECK(child.state() == QProcess::NotRunning);
	CHECK(child.exitStatus() == QProcess::NormalExit && child.exitCode() == 0);
	CHECK(delivered && window.isVisible());

	// A bound but unresponsive endpoint must not look like successful activation.
	QLocalServer silent;
	// Exactly as long as a real server name: a suffix here once exceeded the
	// socket path limit under a long TMPDIR that the real name still fit.
	const auto silentName = serverName(dir.path(), "silent");
	CHECK(silentName != name && silentName.size() == name.size());
	if (!silent.listen(silentName)) {
		qFatal("Failed: silent.listen(%s) in %s: %s", qPrintable(silentName), qPrintable(QDir::tempPath()),
		       qPrintable(silent.errorString()));
	}
	QElapsedTimer timer;
	timer.start();
	CHECK(!activate(silentName, message, 50));
	CHECK(timer.elapsed() >= 40 && timer.elapsed() < 1000);
}
