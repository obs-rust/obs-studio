#include "build/libobs-ported-coreaudio-enum-devices.pch.h"

/* The CoreAudio audio monitor's device enumeration (#7068): the device list
 * the settings UI shows and the ids devices_match() compares. Every Apple
 * property call, property address, CFString conversion, allocation, log and
 * callback is a step of coreaudio-enum-devices-adapter.c.h, so the core in
 * rust/obs-audio-monitoring/src/coreaudio_enum_devices.rs replaces this file
 * statement for statement. The walk, its branches and its cleanup order stay
 * here. */

static bool obs_enum_audio_monitoring_device(obs_enum_audio_device_cb cb, void *data, AudioDeviceID id,
					     bool allow_inputs)
{
	UInt32 size;
	CFStringRef cf_name = NULL;
	CFStringRef cf_uid = NULL;
	char *name = NULL;
	char *uid = NULL;
	OSStatus stat;
	bool cont = true;

	/* Check if the device is capable of audio output. */
	size = coreaudio_enum_device_streams_size(id);
	if (!coreaudio_device_listed(allow_inputs, size))
		return true;

	stat = coreaudio_enum_device_uid(id, &cf_uid);
	if (!coreaudio_enum_success(stat, __FUNCTION__, "get audio device UID"))
		goto fail;

	stat = coreaudio_enum_device_name(id, &cf_name);
	if (!coreaudio_enum_success(stat, __FUNCTION__, "get audio device name"))
		goto fail;

	name = coreaudio_enum_copy_cstr(cf_name);
	if (!name) {
		coreaudio_enum_log_conversion(__FUNCTION__, "name");
		goto fail;
	}

	uid = coreaudio_enum_copy_cstr(cf_uid);
	if (!uid) {
		coreaudio_enum_log_conversion(__FUNCTION__, "uid");
		goto fail;
	}

	cont = coreaudio_enum_call_callback(cb, data, name, uid);

fail:
	coreaudio_enum_bfree(name);
	coreaudio_enum_bfree(uid);
	if (cf_name)
		coreaudio_enum_cf_release(cf_name);
	if (cf_uid)
		coreaudio_enum_cf_release(cf_uid);
	return cont;
}

static void enum_audio_devices(obs_enum_audio_device_cb cb, void *data, bool allow_inputs)
{
	UInt32 size = 0;
	UInt32 first_size;
	UInt32 count;
	OSStatus stat;
	AudioDeviceID *ids;

	stat = coreaudio_enum_device_list_size(&size);
	if (!coreaudio_enum_success(stat, __FUNCTION__, "get data size"))
		return;

	ids = coreaudio_enum_malloc(size);
	if (!ids)
		return;
	first_size = size;

	stat = coreaudio_enum_get_device_list(ids, &size);
	if (coreaudio_enum_success(stat, __FUNCTION__, "get data")) {
		count = coreaudio_device_count(first_size, size, sizeof(AudioDeviceID));
		for (UInt32 i = 0; i < count; i++) {
			if (!obs_enum_audio_monitoring_device(cb, data, ids[i], allow_inputs))
				break;
		}
	}

	coreaudio_enum_free(ids);
}

void obs_enum_audio_monitoring_devices(obs_enum_audio_device_cb cb, void *data)
{
	enum_audio_devices(cb, data, false);
}

static bool alloc_default_id(void *data, const char *name, const char *id)
{
	char **p_id = data;
	UNUSED_PARAMETER(name);

	*p_id = coreaudio_enum_bstrdup(id);
	return false;
}

static void get_default_id(char **p_id)
{
	if (*p_id)
		return;

	OSStatus stat;
	AudioDeviceID id = 0;

	stat = coreaudio_enum_default_output_device(&id);
	if (coreaudio_enum_success(stat, __FUNCTION__, "AudioObjectGetPropertyData"))
		obs_enum_audio_monitoring_device(alloc_default_id, p_id, id, true);
	if (!*p_id)
		*p_id = coreaudio_enum_bzalloc(1);
}

struct device_name_info {
	const char *id;
	char *name;
};

static bool enum_device_name(void *data, const char *name, const char *id)
{
	struct device_name_info *info = data;

	if (strcmp(info->id, id) == 0) {
		info->name = coreaudio_enum_bstrdup(name);
		return false;
	}

	return true;
}

bool devices_match(const char *id1, const char *id2)
{
	struct device_name_info info = {0};
	char *default_id = NULL;
	char *name1 = NULL;
	char *name2 = NULL;
	bool match;

	if (!id1 || !id2)
		return false;

	if (coreaudio_device_is_default(id1)) {
		get_default_id(&default_id);
		id1 = default_id;
	}
	if (coreaudio_device_is_default(id2)) {
		get_default_id(&default_id);
		id2 = default_id;
	}

	info.id = id1;
	enum_audio_devices(enum_device_name, &info, true);
	name1 = info.name;

	info.name = NULL;
	info.id = id2;
	enum_audio_devices(enum_device_name, &info, true);
	name2 = info.name;

	match = coreaudio_device_names_match(name1, name2);
	coreaudio_enum_bfree(default_id);
	coreaudio_enum_bfree(name1);
	coreaudio_enum_bfree(name2);

	return match;
}

static bool find_loopback_cb(void *param, const char *name, const char *id)
{
	UNUSED_PARAMETER(name);
	char **p_id = param;

	if (!coreaudio_device_is_input(id)) {
		*p_id = coreaudio_enum_bstrdup(id);
		return false;
	}
	return true;
}

void get_desktop_default_id(char **p_id)
{
	if (*p_id)
		return;

	AudioDeviceID id = 0;
	OSStatus stat = coreaudio_enum_system_output_device(&id);

	if (coreaudio_enum_success(stat, __FUNCTION__, "AudioObjectGetPropertyData")) {
		/* Try system default output first */
		obs_enum_audio_monitoring_device(alloc_default_id, p_id, id, false);

		/* If not a loopback, try to find a virtual (non-input) device instead */
		if (*p_id && coreaudio_device_is_input(*p_id)) {
			coreaudio_enum_bfree(*p_id);
			*p_id = NULL;
			enum_audio_devices(find_loopback_cb, p_id, false);
		}
	}

	if (!*p_id)
		*p_id = coreaudio_enum_bzalloc(1);
}
