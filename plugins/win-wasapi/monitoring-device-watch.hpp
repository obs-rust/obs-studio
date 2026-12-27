#pragma once

#include <cstring>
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

/* Handles a default audio device change for the monitoring device setting
 * (#8014). Windows reports the change on a thread of its own, so the callback
 * only notes it; the UI thread, which owns the setting, reads the selection
 * when the queued check runs. An explicit endpoint does not follow the default
 * device (#8011). */
class MonitoringDefaultDeviceWatch {
public:
	/* On the thread Windows reports device changes on: a default device
	 * changed, and `render` is true for a playback device (eRender). Never
	 * reads the monitoring device setting. True when the caller must queue
	 * the check. */
	bool DefaultDeviceChanged(bool render)
	{
		if (!render) {
			return false;
		}

		std::lock_guard<std::mutex> l(mutex);
		if (stopped) {
			return false;
		}

		const bool queue = !pending;
		pending = true;
		return queue;
	}

	/* The queued check, on the UI thread: given the monitoring device ID
	 * selected now, true when the monitors follow the default device and
	 * need a reset. */
	bool TakeDefault(const char *monitoring_id)
	{
		{
			std::lock_guard<std::mutex> l(mutex);
			if (!pending) {
				return false;
			}
			pending = false;
		}

		return monitoring_id && std::strcmp(monitoring_id, "default") == 0;
	}

	/* The plugin loads again: leave any check queued before unload with
	 * nothing to do. */
	void Start()
	{
		std::lock_guard<std::mutex> l(mutex);
		stopped = false;
		pending = false;
	}

	/* The plugin unloads: a check that is still queued does nothing. */
	void Stop()
	{
		std::lock_guard<std::mutex> l(mutex);
		stopped = true;
		pending = false;
	}

private:
	std::mutex mutex;
	/* A default device change was noted since the last check; true exactly
	 * while a check is queued. */
	bool pending = false;
	bool stopped = false;
};
