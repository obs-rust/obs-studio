/* Stands in for OBSApp, for test_volume_meter_resize. */

#pragma once

#include <util/config-file.h>

#include <QObject>

class OBSApp : public QObject {
	Q_OBJECT

public:
	config_t *GetUserConfig() const { return nullptr; }

signals:
	void StyleChanged();
};

OBSApp *App();
