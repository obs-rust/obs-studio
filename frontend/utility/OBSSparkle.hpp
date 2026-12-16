#pragma once

#include <QObject>
#include <QString>

class QAction;
#ifdef __OBJC__
@class OBSUpdateDelegate;
#endif

class OBSSparkle : public QObject {
	Q_OBJECT

public:
	OBSSparkle(const char *branch, QAction *checkForUpdatesAction);
	void setBranch(const char *branch);
	void checkForUpdates(bool manualCheck);

	void notifyUpdateAvailable(const QString &version, const QString &channel);
	void notifyNoUpdateAvailable();

signals:
	void updateAvailable(const QString &version, const QString &channel);
	void noUpdateAvailable();

private:
#ifdef __OBJC__
	OBSUpdateDelegate *updaterDelegate;
#else
	void *updaterDelegate;
#endif
};
