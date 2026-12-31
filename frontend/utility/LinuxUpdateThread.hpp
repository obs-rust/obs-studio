#pragma once

#include <QThread>

#include <string>

class LinuxUpdateThread : public QThread {
	Q_OBJECT

	bool manualUpdate;

	void run() override;

	void info(const QString &title, const QString &text);
	void notifyNoUpdates(const std::string &current, const std::string &branch);

public:
	explicit LinuxUpdateThread(bool manualUpdate_) : manualUpdate(manualUpdate_) {}
};
