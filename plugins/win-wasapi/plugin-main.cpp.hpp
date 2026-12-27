#include "plugins/win-wasapi/build/win-wasapi-windows.pch.hpp"

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE("win-wasapi", "en-US")

MODULE_EXPORT const char *obs_module_description(void)
{
	return "Windows WASAPI audio input/output sources";
}

void RegisterWASAPIInput();
void RegisterWASAPIDeviceOutput();
void RegisterWASAPIProcessOutput();

WASAPINotify *notify = nullptr;

static MonitoringDeviceWatch monitoring_device_watch;
static MonitoringDefaultDeviceWatch monitoring_default_device_watch;

/* On the UI thread, which owns the monitoring device setting: the selection
 * is read when the queued check runs (#8014). */
static void check_default_device(void *)
{
	/* libobs may be gone by now: only ask it while the plugin is loaded. */
	if (!notify) {
		return;
	}

	const char *id = nullptr;
	obs_get_audio_monitoring_device(nullptr, &id);

	if (monitoring_default_device_watch.TakeDefault(id)) {
		obs_reset_audio_monitoring();
	}
}

/* On a Windows thread: only note a playback default device change and queue
 * the check. The selection belongs to the UI thread, which can free it
 * (#8014). */
static void default_device_changed_callback(EDataFlow flow, ERole, LPCWSTR)
{
	if (monitoring_default_device_watch.DefaultDeviceChanged(flow == eRender)) {
		obs_queue_task(OBS_TASK_UI, check_default_device, nullptr, false);
	}
}

/* On the UI thread, which owns the monitoring device setting. */
static void check_monitoring_device(void *)
{
	/* libobs may be gone by now: only ask it while the plugin is loaded. */
	if (!notify) {
		return;
	}

	const char *id = nullptr;
	obs_get_audio_monitoring_device(nullptr, &id);

	if (monitoring_device_watch.TakeMatch(id)) {
		obs_reset_audio_monitoring();
	}
}

/* On a Windows thread: only remember the device and queue the check. */
static void device_active_callback(LPCWSTR wide_id)
{
	char *id = nullptr;
	os_wcs_to_utf8_ptr(wide_id, 0, &id);
	if (!id) {
		return;
	}

	const bool queue = monitoring_device_watch.DeviceActive(id);
	bfree(id);

	if (queue) {
		obs_queue_task(OBS_TASK_UI, check_monitoring_device, nullptr, false);
	}
}

bool obs_module_load(void)
{
	/* MS says 20348, but process filtering seems to work earlier */
	struct win_version_info ver;
	get_win_ver(&ver);
	struct win_version_info minimum;
	minimum.major = 10;
	minimum.minor = 0;
	minimum.build = 19041;
	minimum.revis = 0;
	const bool process_filter_supported = win_version_compare(&ver, &minimum) >= 0;

	RegisterWASAPIInput();
	RegisterWASAPIDeviceOutput();
	if (process_filter_supported) {
		RegisterWASAPIProcessOutput();
	}

	monitoring_device_watch.Start();
	monitoring_default_device_watch.Start();
	notify = new WASAPINotify(device_active_callback);
	notify->AddDefaultDeviceChangedCallback(obs_current_module(), default_device_changed_callback);

	return true;
}

void obs_module_unload(void)
{
	monitoring_device_watch.Stop();
	monitoring_default_device_watch.Stop();
	if (notify) {
		delete notify;
		notify = nullptr;
	}
}

WASAPINotify *GetNotify()
{
	return notify;
}
