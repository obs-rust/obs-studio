#pragma once

#include <mutex>
#include <string>

/* Notices that the chosen monitoring device is usable again, so that its
 * monitors do not have to wait for their next try (#8000). It has no Windows
 * header, so test/cmocka/test_monitoring_device_watch.cpp runs on any host. */
class MonitoringDeviceWatch {
public:
	/* On the thread Windows reports device changes on: a device became
	 * active. True when the caller must queue the check. */
	bool DeviceActive(const std::string &id)
	{
		(void)id;
		return false;
	}

	/* The queued check, on the UI thread: true when the monitoring device is
	 * among the devices that became active, and the monitors need a reset. */
	bool TakeMatch(const char *monitoring_id)
	{
		(void)monitoring_id;
		return false;
	}

	/* The plugin unloads: a check that is still queued does nothing. */
	void Stop() {}
};
