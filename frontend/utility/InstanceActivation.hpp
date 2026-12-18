#pragma once

#include <QCoreApplication>
#include <QJsonObject>
#include <QString>
#include <functional>

namespace obs::activation {
inline QString serverName(const QString &, const QString &) { return {}; }
inline QJsonObject request(const QString &, const QString &) { return {}; }
inline bool activate(const QString &, const QJsonObject &, int = 2000) { return false; }
class Server {
public:
	bool listen(const QString &, const QString &, std::function<bool(const QJsonObject &)>) { return false; }
};
} // namespace obs::activation
