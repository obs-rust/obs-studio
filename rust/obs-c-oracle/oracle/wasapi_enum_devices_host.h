/* Test-only oracle host for
 * libobs/audio-monitoring/win32/wasapi-enum-devices.c.h (#7051): the device
 * enumeration and devices_match() over a fake COM host - the
 * IMMDeviceEnumerator, IMMDeviceCollection, IMMDevice and IPropertyStore are
 * plain structs whose first member is their vtable, so the file's real COM
 * calls run against them and every call it makes is recorded in order.
 *
 * Two translation units include this header: wasapi_enum_devices_windows.c
 * holds the fakes, the driver and the file under test, and
 * wasapi_enum_devices_adapter_windows.c compiles the adapter
 * (wasapi-enum-devices-adapter.c.h) the hybrid keeps. Both need the renames
 * below to be active before their precompiled header, so the adapter's calls
 * resolve to the fakes here and to the real conversion functions of
 * oracle/platform.c. */
#pragma once

#include <stddef.h>

/* libobs conversions the adapter calls; oracle/platform.c defines the
 * renamed copies. They are renamed before the precompiled header so its
 * declarations carry the oracle names. */
#define os_wcs_to_utf8 oracle_os_wcs_to_utf8
#define os_wcs_to_utf8_ptr oracle_os_wcs_to_utf8_ptr

/* The file's includes, in their own order (the adapter includes this pch
 * first). */
#include "build/libobs-ported-wasapi-enum-devices.pch.h"

/* The exported functions of the file, renamed for the oracle. They are
 * renamed only now, after obs.h declared the originals, so the oracle does
 * not inherit their EXPORT; the prototypes below are what -Wmissing-prototypes
 * wants ahead of the definitions. */
#define obs_enum_audio_monitoring_devices oracle_wasapi_enum_devices
#define obs_audio_monitoring_available oracle_wasapi_enum_available
#define devices_match oracle_wasapi_enum_devices_match

void oracle_wasapi_enum_devices(obs_enum_audio_device_cb cb, void *data);
bool oracle_wasapi_enum_available(void);
bool oracle_wasapi_enum_devices_match(const char *id1, const char *id2);

/* The COM entry points and the one propsys call the adapter makes, renamed
 * only now for the same reason: their declarations come from the headers
 * above, which mark them `__declspec(dllimport)`, and a definition cannot
 * be. */
#define CoCreateInstance oracle_wasapi_enum_co_create_instance
#define CoTaskMemFree oracle_wasapi_enum_co_task_mem_free
#define PropVariantClear oracle_wasapi_enum_prop_variant_clear

HRESULT oracle_wasapi_enum_co_create_instance(REFCLSID clsid, LPUNKNOWN outer, DWORD clsctx, REFIID iid, void **out);
void oracle_wasapi_enum_co_task_mem_free(void *mem);
HRESULT WINAPI oracle_wasapi_enum_prop_variant_clear(PROPVARIANT *pvar);

#include <stdlib.h>
#include <string.h>
#include <wchar.h>

/* ---- trace ---------------------------------------------------------- */

/* Every call the C makes that the Rust core also makes, in order. The names
 * are the ones tests/audio_monitoring/wasapi_enum_fake.rs records. */
void oracle_wasapi_enum_trace(const char *event);
size_t oracle_wasapi_enum_trace_len(void);
const char *oracle_wasapi_enum_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* One scenario per branch of the enumeration and of devices_match(), plus
 * the constant availability answer. */
enum oracle_wasapi_enum_scenario {
	ORACLE_ENUM_TWO_DEVICES = 0,
	ORACLE_ENUM_CALLBACK_STOPS = 1,
	ORACLE_ENUM_CREATE_FAILS = 2,
	ORACLE_ENUM_ENDPOINTS_FAIL = 3,
	ORACLE_ENUM_COUNT_FAILS = 4,
	ORACLE_ENUM_ITEM_FAILS = 5,
	ORACLE_ENUM_GET_ID_FAILS = 6,
	ORACLE_ENUM_OPEN_STORE_FAILS = 7,
	ORACLE_ENUM_GET_VALUE_FAILS = 8,
	ORACLE_ENUM_NO_DEVICES = 9,
	ORACLE_ENUM_MATCH_NULL_LEFT = 10,
	ORACLE_ENUM_MATCH_NULL_RIGHT = 11,
	ORACLE_ENUM_MATCH_EQUAL = 12,
	ORACLE_ENUM_MATCH_DIFFERENT = 13,
	ORACLE_ENUM_MATCH_DEFAULT_LEFT = 14,
	ORACLE_ENUM_MATCH_DEFAULT_RIGHT = 15,
	ORACLE_ENUM_MATCH_DEFAULT_BOTH = 16,
	ORACLE_ENUM_MATCH_DEFAULT_MISMATCH = 17,
	ORACLE_ENUM_MATCH_DEFAULT_ENDPOINT_FAILS = 18,
	ORACLE_ENUM_MATCH_DEFAULT_GET_ID_FAILS = 19,
	ORACLE_ENUM_MATCH_DEFAULT_CREATE_FAILS = 20,
	ORACLE_ENUM_AVAILABLE = 21,
};

/* Runs one scenario from a clean host and leaves the trace, the number of
 * callbacks it delivered and its one result behind. */
void oracle_wasapi_enum_run(int scenario);
/* The scenario's result: devices_match(), the availability answer, or 0 for
 * an enumeration scenario. */
int oracle_wasapi_enum_result(void);
/* How many times the callback ran in the scenario. */
size_t oracle_wasapi_enum_callbacks(void);
