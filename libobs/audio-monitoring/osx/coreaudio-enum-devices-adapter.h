#pragma once

#include <stddef.h>

#include <CoreFoundation/CFString.h>
#include <CoreAudio/CoreAudio.h>

#include "obs.h"

/* The C half of audio-monitoring/osx/coreaudio-enum-devices.c.h (#7068):
 * every CoreAudio property read, CFString conversion and release, allocation,
 * log and call to the caller's callback. The C bodies keep the two-call walks,
 * the branches and the cleanup order; the safe core in
 * rust/obs-audio-monitoring/src/coreaudio_enum_devices.rs asks for the same
 * steps in the same order, so the two can be compared call for call. These
 * names stay inside libobs; none is declared EXPORT. */

/* `AudioObjectGetPropertyDataSize` on the device's output stream list
 * (`kAudioDevicePropertyStreams`, `kAudioDevicePropertyScopeOutput`): its
 * byte size, or 0 when the call failed (the reference ignores the status). */
UInt32 coreaudio_enum_device_streams_size(AudioDeviceID id);

/* `AudioObjectGetPropertyData` for the device's UID and name CFStrings, with
 * the output scope the reference's shared address keeps. On failure `*out`
 * is NULL. */
OSStatus coreaudio_enum_device_uid(AudioDeviceID id, CFStringRef *out);
OSStatus coreaudio_enum_device_name(AudioDeviceID id, CFStringRef *out);

/* `AudioObjectGetPropertyDataSize`/`AudioObjectGetPropertyData` for the
 * system's device list (`kAudioHardwarePropertyDevices`, global scope). */
OSStatus coreaudio_enum_device_list_size(UInt32 *size);
OSStatus coreaudio_enum_get_device_list(AudioDeviceID *ids, UInt32 *size);

/* `AudioObjectGetPropertyData` for the default output and default system
 * output devices (global scope). `*id` starts as `kAudioObjectUnknown`. */
OSStatus coreaudio_enum_default_output_device(AudioDeviceID *id);
OSStatus coreaudio_enum_system_output_device(AudioDeviceID *id);

/* `cfstr_copy_cstr(cfstr, kCFStringEncodingUTF8)`, freed with
 * coreaudio_enum_bfree(), and `CFRelease(cfstr)`. */
char *coreaudio_enum_copy_cstr(CFStringRef cfstr);
void coreaudio_enum_cf_release(CFStringRef cfstr);

/* `success_(stat, func, call)` from mac-helpers.h, logging the failed call
 * with the function name the caller passed. */
bool coreaudio_enum_success(OSStatus stat, const char *func, const char *call);

/* `blog(LOG_WARNING, "%s: failed to convert %s", func, what)`. */
void coreaudio_enum_log_conversion(const char *func, const char *what);

/* The libobs/allocator calls the C bodies make. */
void *coreaudio_enum_malloc(size_t size);
void coreaudio_enum_free(void *ptr);
char *coreaudio_enum_bstrdup(const char *str);
void *coreaudio_enum_bzalloc(size_t size);
void coreaudio_enum_bfree(void *ptr);

/* `cb(data, name, id)`: true keeps the walk going. */
bool coreaudio_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *name, const char *id);
