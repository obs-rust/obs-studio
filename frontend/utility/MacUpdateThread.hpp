#pragma once

#include <QThread>

class MacUpdateThread : public QThread {
	Q_OBJECT

	bool manualUpdate;

	virtual void run() override;

signals:
	void Result(const QString &branch, bool manual);

public:
	MacUpdateThread(bool manual) : manualUpdate(manual) {}
};
