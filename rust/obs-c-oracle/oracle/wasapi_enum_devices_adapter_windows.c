/* Test-only oracle: the hybrid's C half of the WASAPI monitor's device
 * enumeration (#7051), libobs/audio-monitoring/win32/wasapi-enum-devices-
 * adapter.c.h, in a translation unit of its own, so the extraction and then
 * the Rust port of the reference file are compiled by the test build as well
 * as by libobs. Its body is the adapter wasapi-enum-devices.c.h calls; the
 * fakes and the trace live in wasapi_enum_devices_windows.c.
 *
 * wasapi_enum_devices_host.h renames the libobs and COM calls to the oracle's
 * fakes, so this file needs none of its own. Windows-only. */

#include "wasapi_enum_devices_host.h"
#include "audio-monitoring/win32/wasapi-enum-devices-adapter.c.h"
