#pragma once

#include <QCoreApplication>
#include <QCryptographicHash>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLockFile>
#include <QSaveFile>
#include <QTimer>
#include <functional>
#include <memory>

namespace obs::activation {
inline constexpr qint64 maxMessage = 16384;
// macOS allows 103 characters, Linux 107. Leave some room.
inline constexpr qsizetype maxSocketPath = 96;

inline QString serverName(const QString &configDir, const QString &user)
{
	const QFileInfo info(configDir);
	const QString canonical = info.canonicalFilePath();
	const auto path = canonical.isEmpty() ? QDir::cleanPath(info.absoluteFilePath()) : canonical;
	const auto identity = user.toUtf8() + '\0' + path.toUtf8();
	return "obs-activate-" +
	       QString::fromLatin1(QCryptographicHash::hash(identity, QCryptographicHash::Sha256).toHex().left(40));
}

/* The place of the socket, the same for the running OBS and for a second
 * launch. Qt puts a socket without a path in the temporary directory, but a
 * socket path has a limit of about 100 characters, and TMPDIR can differ
 * between two launches (#7723). So it goes in XDG_RUNTIME_DIR, the user's own
 * directory for sockets, when there is one that is not too long. */
inline QString socketAddress(const QString &name)
{
	const QString runtime = qEnvironmentVariable("XDG_RUNTIME_DIR");
	if (!QDir::isAbsolutePath(runtime) || !QFileInfo(runtime).isDir()) {
		return name;
	}
	const QString path = QDir(runtime).filePath(name);
	return QFile::encodeName(path).size() <= maxSocketPath ? path : name;
}

inline QJsonObject request(const QString &token, const QString &startupId)
{
	return {{"version", 1},
		{"command", "activate"},
		{"xdg_activation_token", token},
		{"desktop_startup_id", startupId}};
}

inline bool validRequest(const QJsonObject &message)
{
	return message["version"].toInt() == 1 && message["command"].toString() == "activate" &&
	       message["xdg_activation_token"].isString() && message["desktop_startup_id"].isString();
}

// One total deadline, including connection, write and acknowledgement. A successful
// write alone does not prove that the GUI handled the request.
inline bool activate(const QString &name, const QJsonObject &message, int timeout = 2000)
{
	const auto bytes = QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n';
	if (!validRequest(message) || bytes.size() > maxMessage || timeout <= 0) {
		return false;
	}
	QElapsedTimer elapsed;
	elapsed.start();
	auto remaining = [&]() {
		return qMax(0, timeout - static_cast<int>(elapsed.elapsed()));
	};
	QLocalSocket socket;
	socket.connectToServer(socketAddress(name));
	if (!socket.waitForConnected(remaining()) || socket.write(bytes) != bytes.size()) {
		return false;
	}
	while (socket.bytesToWrite() > 0) {
		if (!socket.waitForBytesWritten(remaining())) {
			return false;
		}
	}
	QByteArray reply;
	while (remaining() > 0 && reply.size() < maxMessage) {
		reply += socket.readAll();
		if (reply.contains('\n')) {
			return reply == "activated\n";
		}
		if (!socket.waitForReadyRead(remaining())) {
			return false;
		}
	}
	return false;
}

inline QString metadataPath(const QString &directory, const QString &name)
{
	return QDir(directory).filePath(name + ".json");
}

inline QJsonObject runningInfo(const QString &directory, const QString &name)
{
	QLockFile lock(QDir(directory).filePath(name + ".lock"));
	qint64 pid = 0;
	QString host, app;
	if (!lock.getLockInfo(&pid, &host, &app)) {
		return {};
	}
	QFile file(metadataPath(directory, name));
	if (!file.open(QIODevice::ReadOnly)) {
		return {{"pid", pid}};
	}
	const auto info = QJsonDocument::fromJson(file.read(maxMessage)).object();
	// Never attach a previous instance's display to a different owner.
	return info["pid"].toInteger() == pid ? info : QJsonObject{{"pid", pid}};
}

using Handler = std::function<bool(const QJsonObject &)>;

/* Answer one request: a valid message the handler accepts gets "activated". */
inline void serve(QLocalSocket *socket, const Handler &handler)
{
	if (socket->bytesAvailable() > maxMessage) {
		socket->abort();
		return;
	}
	if (!socket->canReadLine()) {
		return;
	}
	const auto message = QJsonDocument::fromJson(socket->readLine(maxMessage)).object();
	if (validRequest(message) && handler(message)) {
		socket->write("activated\n");
	}
	socket->disconnectFromServer();
}

inline void writeMetadata(const QString &path, const QString &display)
{
	QSaveFile file(path);
	if (file.open(QIODevice::WriteOnly)) {
		file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner);
		file.write(QJsonDocument(QJsonObject{{"pid", QCoreApplication::applicationPid()}, {"display", display}})
				   .toJson());
		file.commit();
	}
}

class Server {
	QLocalServer server;
	std::unique_ptr<QLockFile> lock;
	QString metadata;
	QString problem;

	void accept(const Handler &handler)
	{
		while (auto socket = server.nextPendingConnection()) {
			socket->setParent(&server);
			socket->setReadBufferSize(maxMessage + 1);
			QObject::connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
			QTimer::singleShot(2000, socket, &QObject::deleteLater);
			QObject::connect(socket, &QLocalSocket::readyRead, socket,
					 [socket, handler]() { serve(socket, handler); });
			serve(socket, handler);
		}
	}

public:
	~Server()
	{
		server.close();
		if (lock && lock->isLocked()) {
			QFile::remove(metadata);
		}
	}

	bool listen(const QString &name, const QString &directory, const Handler &handler, const QString &display = {})
	{
		lock = std::make_unique<QLockFile>(QDir(directory).filePath(name + ".lock"));
		// A live owner is never displaced merely because it has been up >30 s.
		lock->setStaleLockTime(0);
		if (!lock->tryLock(0)) {
			problem = "another OBS holds " + lock->fileName();
			return false;
		}
		// Only the lock owner may remove a socket left by a crashed process.
		const QString address = socketAddress(name);
		QLocalServer::removeServer(address);
		server.setSocketOptions(QLocalServer::UserAccessOption);
		if (!server.listen(address)) {
			problem = server.errorString();
			lock->unlock();
			return false;
		}
		metadata = metadataPath(directory, name);
		writeMetadata(metadata, display);
		QObject::connect(&server, &QLocalServer::newConnection, &server,
				 [this, handler]() { accept(handler); });
		return true;
	}

	/* Why the last listen() failed. */
	QString error() const { return problem; }
};
} // namespace obs::activation
