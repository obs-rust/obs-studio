/* Unity group (BUILD.md): the C half of the Windows WASAPI monitor device
 * enumeration (#7051). Every COM call, conversion and the callback are steps
 * here; the safe core in rust/obs-audio-monitoring/src/wasapi_enum_devices.rs
 * decides which one runs and in what order. */

#include "libobs/build/libobs-ported-wasapi-enum-devices.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-enum-devices-adapter.c.h"
