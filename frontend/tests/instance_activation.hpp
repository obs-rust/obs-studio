#pragma once

#include "../utility/InstanceActivation.hpp"
#include <QElapsedTimer>
#include <QEventLoop>
#include <QFileInfo>
#include <QLocalServer>
#include <QProcess>
#include <QScopeGuard>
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
	const auto silentAddress = socketAddress(silentName);
	if (!silent.listen(silentAddress)) {
		qFatal("Failed: silent.listen(%s) in %s: %s", qPrintable(silentAddress), qPrintable(QDir::tempPath()),
		       qPrintable(silent.errorString()));
	}
	QElapsedTimer timer;
	timer.start();
	CHECK(!activate(silentName, message, 50));
	CHECK(timer.elapsed() >= 40 && timer.elapsed() < 1000);
}

/* Whether a second process, with a TMPDIR of its own, reaches the listener. */
inline bool secondLaunchActivates(const QString &name, const QString &temporary)
{
	auto environment = QProcessEnvironment::systemEnvironment();
	environment.insert("TMPDIR", temporary);
	QProcess child;
	child.setProcessEnvironment(environment);
	QEventLoop loop;
	QObject::connect(&child, &QProcess::finished, &loop, &QEventLoop::quit);
	QTimer::singleShot(5000, &loop, &QEventLoop::quit);
	child.start(QCoreApplication::applicationFilePath(), {"--activation-client", name});
	loop.exec();
	return child.state() == QProcess::NotRunning && child.exitStatus() == QProcess::NormalExit &&
	       child.exitCode() == 0;
}

/* The socket is found whatever TMPDIR is, long or different (#7723). */
inline void testActivationSocketPlace()
{
	using namespace obs::activation;
	const auto runtimeBefore = qgetenv("XDG_RUNTIME_DIR");
	const auto temporaryBefore = qgetenv("TMPDIR");
	const auto restore = qScopeGuard([&]() {
		qputenv("XDG_RUNTIME_DIR", runtimeBefore);
		qputenv("TMPDIR", temporaryBefore);
	});
	/* Not in TMPDIR, which is long on some CI runners. */
	QTemporaryDir dir("/tmp/obs-XXXXXX");
	CHECK(dir.isValid());
	const QDir root(dir.path());
	const QString longName(60, 't');
	CHECK(root.mkdir("run") && root.mkdir("other") && root.mkdir(longName));
	const QString runtime = root.filePath("run");
	const QString longTemporary = root.filePath(longName);
	const auto name = serverName(dir.path(), "user");
	const auto accept = [](const QJsonObject &) {
		return true;
	};

	qputenv("TMPDIR", longTemporary.toUtf8());
	qputenv("XDG_RUNTIME_DIR", runtime.toUtf8());
	{
		Server server;
		CHECK(server.listen(name, dir.path(), accept));
		CHECK(QFileInfo::exists(runtime + "/" + name));
		CHECK(secondLaunchActivates(name, longTemporary));
		CHECK(secondLaunchActivates(name, root.filePath("other")));
	}
	CHECK(!QFileInfo::exists(runtime + "/" + name));

	/* No usable runtime directory: the temporary directory, as before. */
	for (const QString &unusable : {QString(), QString("run"), root.filePath("missing"), longTemporary}) {
		qputenv("XDG_RUNTIME_DIR", unusable.toUtf8());
		CHECK(socketAddress(name) == name);
	}

	/* No place at all: the reason is there for the log. */
	Server server;
	CHECK(!server.listen(name, dir.path(), accept));
	CHECK(!server.error().isEmpty());
}
