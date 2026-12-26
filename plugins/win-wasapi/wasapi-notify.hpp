#pragma once

#include <util/windows/ComPtr.hpp>
#include <mmdeviceapi.h>

#include <unordered_map>
#include <functional>
#include <mutex>

typedef std::function<void(EDataFlow, ERole, LPCWSTR)> WASAPINotifyDefaultDeviceChangedCallback;
typedef std::function<void(LPCWSTR)> WASAPINotifyDeviceActiveCallback;

class NotificationClient;

class WASAPINotify {
public:
	/* The callback runs on a Windows thread when a device becomes active. */
	explicit WASAPINotify(WASAPINotifyDeviceActiveCallback device_active);
	~WASAPINotify();

	void AddDefaultDeviceChangedCallback(void *handle, WASAPINotifyDefaultDeviceChangedCallback cb);
	void RemoveDefaultDeviceChangedCallback(void *handle);

private:
	void OnDefaultDeviceChanged(EDataFlow flow, ERole role, LPCWSTR id);

	std::mutex mutex;

	ComPtr<IMMDeviceEnumerator> enumerator;
	ComPtr<NotificationClient> notificationClient;

	std::unordered_map<void *, WASAPINotifyDefaultDeviceChangedCallback> defaultDeviceChangedCallbacks;
};
