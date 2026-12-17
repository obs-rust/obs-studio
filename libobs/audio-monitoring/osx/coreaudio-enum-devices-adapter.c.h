#include "build/libobs-ported-coreaudio-enum-devices.pch.h"

/* The C half of the CoreAudio monitor's device enumeration (#7068). Every
 * Apple property call, property address, CFString conversion, allocation,
 * log and callback is a step here; the safe core in
 * rust/obs-audio-monitoring/src/coreaudio_enum_devices.rs decides which one
 * runs and in what order. The adapter defines no EXPORT: coreaudio_enum_*
 * stay inside libobs. */

UInt32 coreaudio_enum_device_streams_size(AudioDeviceID id)
{
	AudioObjectPropertyAddress addr = {kAudioDevicePropertyStreams, kAudioDevicePropertyScopeOutput,
					   kAudioObjectPropertyElementMain};
	UInt32 size = 0;

	AudioObjectGetPropertyDataSize(id, &addr, 0, NULL, &size);
	return size;
}

OSStatus coreaudio_enum_device_uid(AudioDeviceID id, CFStringRef *out)
{
	AudioObjectPropertyAddress addr = {kAudioDevicePropertyDeviceUID, kAudioDevicePropertyScopeOutput,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(CFStringRef);

	*out = NULL;
	return AudioObjectGetPropertyData(id, &addr, 0, NULL, &size, out);
}

OSStatus coreaudio_enum_device_name(AudioDeviceID id, CFStringRef *out)
{
	AudioObjectPropertyAddress addr = {kAudioDevicePropertyDeviceNameCFString, kAudioDevicePropertyScopeOutput,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(CFStringRef);

	*out = NULL;
	return AudioObjectGetPropertyData(id, &addr, 0, NULL, &size, out);
}

OSStatus coreaudio_enum_device_list_size(UInt32 *size)
{
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};

	return AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, size);
}

OSStatus coreaudio_enum_get_device_list(AudioDeviceID *ids, UInt32 *size)
{
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};

	return AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, size, ids);
}

OSStatus coreaudio_enum_default_output_device(AudioDeviceID *id)
{
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal,
					   kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(*id);

	*id = 0;
	return AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, id);
}

OSStatus coreaudio_enum_system_output_device(AudioDeviceID *id)
{
	AudioObjectPropertyAddress addr = {kAudioHardwarePropertyDefaultSystemOutputDevice,
					   kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
	UInt32 size = sizeof(*id);

	*id = 0;
	return AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, id);
}

char *coreaudio_enum_copy_cstr(CFStringRef cfstr)
{
	return cfstr_copy_cstr(cfstr, kCFStringEncodingUTF8);
}

void coreaudio_enum_cf_release(CFStringRef cfstr)
{
	CFRelease(cfstr);
}

bool coreaudio_enum_success(OSStatus stat, const char *func, const char *call)
{
	return success_(stat, func, call);
}

void coreaudio_enum_log_conversion(const char *func, const char *what)
{
	blog(LOG_WARNING, "%s: failed to convert %s", func, what);
}

void *coreaudio_enum_malloc(size_t size)
{
	return malloc(size);
}

void coreaudio_enum_free(void *ptr)
{
	free(ptr);
}

char *coreaudio_enum_bstrdup(const char *str)
{
	return bstrdup(str);
}

void *coreaudio_enum_bzalloc(size_t size)
{
	return bzalloc(size);
}

void coreaudio_enum_bfree(void *ptr)
{
	bfree(ptr);
}

bool coreaudio_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *name, const char *id)
{
	return cb(data, name, id);
}
