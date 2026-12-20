#pragma once

/* Stand-in for the application (test_volume_meter_early_audio): the members
 * of OBSApp that frontend/components/VolumeMeter.cpp.hpp uses. */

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
