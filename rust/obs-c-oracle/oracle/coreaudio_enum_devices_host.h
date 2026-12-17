/* Test-only oracle host for
 * libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h and
 * coreaudio-monitoring-available.c.h (#7068): the CoreAudio monitor's device
 * enumeration, devices_match(), get_desktop_default_id() and the availability
 * answer over a fake property store in oracle/coreaudio_enum_devices.c.
 *
 * Two translation units include this header: coreaudio_enum_devices.c holds
 * the fakes, the driver and the two files under test, and
 * coreaudio_enum_devices_adapter.c compiles the adapter
 * (coreaudio-enum-devices-adapter.c.h) the hybrid keeps. Both need the
 * renames below to be active before their precompiled header, so the
 * adapter's calls resolve to the fakes here and its libobs allocation calls
 * route through the trace. */
#pragma once

#include <stddef.h>

/* The libobs allocation, log and conversion calls the adapter and the
 * reference make, renamed before the precompiled header so its declarations
 * carry the oracle names. bstrdup() and bzalloc() are static inline in
 * util/bmem.h and reach bmemdup() and bmalloc(); those two are renamed so
 * their calls land in the fakes too. */
#define bmalloc oracle_coreaudio_enum_bmalloc
#define bmemdup oracle_coreaudio_enum_bmemdup
#define bfree oracle_coreaudio_enum_bfree
#define blog oracle_coreaudio_enum_blog
#define cfstr_copy_cstr oracle_coreaudio_enum_cfstr_copy_cstr

/* The CoreFoundation and CoreAudio entry points, renamed before the
 * precompiled header so its fake-header declarations carry the oracle names. */
#define CFRelease oracle_coreaudio_enum_cf_release
#define AudioObjectGetPropertyDataSize oracle_coreaudio_enum_get_property_data_size
#define AudioObjectGetPropertyData oracle_coreaudio_enum_get_property_data

/* The files' includes, in their own order (the adapter includes this pch
 * first). */
#include "build/libobs-ported-coreaudio-enum-devices.pch.h"

/* The entry points of the files under test, renamed for the oracle. They are
 * renamed only now, after obs.h declared the originals, so the oracle does
 * not inherit their EXPORT; the prototypes below are what
 * -Wmissing-prototypes wants ahead of the definitions. */
#define obs_enum_audio_monitoring_devices oracle_coreaudio_enum_enum_devices
#define obs_audio_monitoring_available oracle_coreaudio_enum_available
#define devices_match oracle_coreaudio_enum_devices_match
#define get_desktop_default_id oracle_coreaudio_enum_get_desktop_default_id

void oracle_coreaudio_enum_enum_devices(obs_enum_audio_device_cb cb, void *data);
bool oracle_coreaudio_enum_available(void);
bool oracle_coreaudio_enum_devices_match(const char *id1, const char *id2);
void oracle_coreaudio_enum_get_desktop_default_id(char **p_id);

/* The fakes' prototypes, so every definition has one ahead of it. */
void *oracle_coreaudio_enum_bmalloc(size_t size);
void *oracle_coreaudio_enum_bmemdup(const void *ptr, size_t size);
void oracle_coreaudio_enum_bfree(void *ptr);
void oracle_coreaudio_enum_blog(int log_level, const char *format, ...);
char *oracle_coreaudio_enum_cfstr_copy_cstr(CFStringRef cfstr, CFStringEncoding cfstr_enc);
void oracle_coreaudio_enum_cf_release(CFStringRef cfstr);
OSStatus oracle_coreaudio_enum_get_property_data_size(AudioObjectID in_object_id,
						      const AudioObjectPropertyAddress *in_address,
						      UInt32 in_qualifier_data_size, const void *in_qualifier_data,
						      UInt32 *out_data_size);
OSStatus oracle_coreaudio_enum_get_property_data(AudioObjectID in_object_id,
						 const AudioObjectPropertyAddress *in_address,
						 UInt32 in_qualifier_data_size, const void *in_qualifier_data,
						 UInt32 *io_data_size, void *out_data);

/* ---- trace ---------------------------------------------------------- */

/* Every call the C makes that the Rust core also makes, in order. The names
 * are the ones tests/audio_monitoring/coreaudio_enum_fake.rs records. */
size_t oracle_coreaudio_enum_trace_len(void);
const char *oracle_coreaudio_enum_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* One scenario per branch of the enumeration, devices_match(),
 * get_desktop_default_id() and the constant availability answer. */
enum oracle_coreaudio_enum_scenario {
	ORACLE_CA_ENUM_TWO_DEVICES = 0,
	ORACLE_CA_ENUM_CALLBACK_STOPS = 1,
	ORACLE_CA_ENUM_STREAMS_ZERO_SKIPPED = 2,
	ORACLE_CA_ENUM_LIST_SIZE_FAILS = 3,
	ORACLE_CA_ENUM_LIST_DATA_FAILS = 4,
	ORACLE_CA_ENUM_UID_FAILS = 5,
	ORACLE_CA_ENUM_NAME_FAILS = 6,
	ORACLE_CA_ENUM_NAME_CONVERSION_FAILS = 7,
	ORACLE_CA_ENUM_UID_CONVERSION_FAILS = 8,
	ORACLE_CA_ENUM_NO_DEVICES = 9,
	ORACLE_CA_MATCH_NULL_LEFT = 10,
	ORACLE_CA_MATCH_NULL_RIGHT = 11,
	ORACLE_CA_MATCH_EQUAL = 12,
	ORACLE_CA_MATCH_DIFFERENT = 13,
	ORACLE_CA_MATCH_DEFAULT_LEFT = 14,
	ORACLE_CA_MATCH_DEFAULT_RIGHT = 15,
	ORACLE_CA_MATCH_DEFAULT_BOTH = 16,
	ORACLE_CA_MATCH_DEFAULT_MISMATCH = 17,
	ORACLE_CA_MATCH_DEFAULT_OUTPUT_FAILS = 18,
	ORACLE_CA_MATCH_DEFAULT_UID_FAILS = 19,
	ORACLE_CA_MATCH_DEFAULT_STREAMS_ZERO = 20,
	ORACLE_CA_MATCH_SAME_NAME_DIFFERENT_UID = 21,
	ORACLE_CA_DESKTOP_ALREADY_SET = 22,
	ORACLE_CA_DESKTOP_VIRTUAL_SYSTEM_OUTPUT = 23,
	ORACLE_CA_DESKTOP_NONVIRTUAL_FALLS_BACK = 24,
	ORACLE_CA_DESKTOP_NO_VIRTUAL_EMPTY = 25,
	ORACLE_CA_DESKTOP_SYSTEM_FAILS = 26,
	ORACLE_CA_DESKTOP_SYSTEM_STREAMS_ZERO = 27,
	ORACLE_CA_DESKTOP_SYSTEM_UID_FAILS = 28,
	ORACLE_CA_AVAILABLE = 29,
};

/* Runs one `enum oracle_coreaudio_enum_scenario` from a clean host and
 * leaves the trace, the callback count and the result behind. */
void oracle_coreaudio_enum_run(int scenario);
/* The scenario's boolean result: devices_match() or the availability
 * answer; 0 for the other scenarios. */
int oracle_coreaudio_enum_result(void);
/* The scenario's id result for get_desktop_default_id(), or "" for the
 * other scenarios. */
const char *oracle_coreaudio_enum_id(void);
/* How many times the caller's callback ran in the scenario. */
size_t oracle_coreaudio_enum_callbacks(void);
