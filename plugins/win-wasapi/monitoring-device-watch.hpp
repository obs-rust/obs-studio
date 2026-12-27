#pragma once

#include <mutex>
#include <string>
#include <utility>
#include <vector>

/* Notices that the chosen monitoring device is usable again, so that its
 * monitors do not have to wait for their next try (#8000). It has no Windows
 * header, so test/cmocka/test_monitoring_device_watch.cpp runs on any host. */
class MonitoringDeviceWatch {
public:
	/* On the thread Windows reports device changes on: a device became
	 * active. True when the caller must queue the check. */
	bool DeviceActive(const std::string &id)
	{
		std::lock_guard<std::mutex> l(mutex);
		if (stopped) {
			return false;
		}

		const bool queue = active.empty();
		for (const std::string &known : active) {
			if (known == id) {
				return false;
			}
		}
		active.push_back(id);
		return queue;
	}

	/* The queued check, on the UI thread: true when the monitoring device is
	 * among the devices that became active, and the monitors need a reset. */
	bool TakeMatch(const char *monitoring_id)
	{
		std::vector<std::string> ids;
		{
			std::lock_guard<std::mutex> l(mutex);
			ids = std::exchange(active, {});
		}

		for (const std::string &id : ids) {
			if (monitoring_id && id == monitoring_id) {
				return true;
			}
		}
		return false;
	}

	/* The plugin loads again: watch activations again, and leave any check
	 * queued before unload with nothing to match. */
	void Start()
	{
		std::lock_guard<std::mutex> l(mutex);
		stopped = false;
		active.clear();
	}

	/* The plugin unloads: a check that is still queued does nothing. */
	void Stop()
	{
		std::lock_guard<std::mutex> l(mutex);
		stopped = true;
		active.clear();
	}

private:
	std::mutex mutex;
	/* Devices that became active since the last check. Not empty exactly while
	 * a check is queued. */
	std::vector<std::string> active;
	bool stopped = false;
};
