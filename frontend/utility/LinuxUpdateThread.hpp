#pragma once

#include <QThread>

class LinuxUpdateThread : public QThread {
	Q_OBJECT

	bool manualUpdate;

	virtual void run() override;

	void info(const QString &title, const QString &text);

private slots:
	void infoMsg(const QString &title, const QString &text);

public:
	explicit LinuxUpdateThread(bool manualUpdate_) : manualUpdate(manualUpdate_) {}
};
