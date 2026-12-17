/* Test stand-in for libobs/build/libobs-ported-coreaudio-enum-devices.pch.h,
 * the group header of the CoreAudio monitor's device enumeration (#7068), for
 * test_coreaudio_enum_alloc: the fakes of libobs-macos.pch.h plus the
 * coreaudio_enum_* steps audio-monitoring/osx/coreaudio-enum-devices.c takes
 * from the adapter (coreaudio-enum-devices-adapter.h, which itself reads the
 * Apple headers and obs.h). No Apple or libobs header is read here. The test
 * and coreaudio-enum-devices-adapter.c.h define the functions declared here. */

#pragma once

/* test_coreaudio_enum_alloc no longer calls success_() itself: the reference
 * asks the adapter for it, and -Wunused-function (a warning in the test's own
 * translation unit under CMAKE_COMPILE_WARNING_AS_ERROR) reports the static
 * definition mac-helpers.h brings in. */
#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#elif defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#endif
#include "test/cmocka/coreaudio-enum-stubs/build/libobs-macos.pch.h"
#if defined(__clang__)
#pragma clang diagnostic pop
#elif defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* audio-monitoring/osx/coreaudio-enum-devices-adapter.h. */
UInt32 coreaudio_enum_device_streams_size(AudioDeviceID id);
OSStatus coreaudio_enum_device_uid(AudioDeviceID id, CFStringRef *out);
OSStatus coreaudio_enum_device_name(AudioDeviceID id, CFStringRef *out);
OSStatus coreaudio_enum_device_list_size(UInt32 *size);
OSStatus coreaudio_enum_get_device_list(AudioDeviceID *ids, UInt32 *size);
OSStatus coreaudio_enum_default_output_device(AudioDeviceID *id);
OSStatus coreaudio_enum_system_output_device(AudioDeviceID *id);
char *coreaudio_enum_copy_cstr(CFStringRef cfstr);
void coreaudio_enum_cf_release(CFStringRef cfstr);
bool coreaudio_enum_success(OSStatus stat, const char *func, const char *call);
void coreaudio_enum_log_conversion(const char *func, const char *what);
void *coreaudio_enum_malloc(size_t size);
void coreaudio_enum_free(void *ptr);
char *coreaudio_enum_bstrdup(const char *str);
void *coreaudio_enum_bzalloc(size_t size);
void coreaudio_enum_bfree(void *ptr);
bool coreaudio_enum_call_callback(obs_enum_audio_device_cb cb, void *data, const char *name, const char *id);
