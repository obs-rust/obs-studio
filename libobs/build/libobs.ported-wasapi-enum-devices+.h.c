/* Unity group (BUILD.md): the C reference of the Windows WASAPI monitor device
 * enumeration (#7051). The hybrid replaces both files with
 * rust/obs-audio-monitoring/src/wasapi_enum_devices.rs and keeps only the
 * adapter group, libobs.rust-wasapi-enum-devices. */

#include "libobs/build/libobs-ported-wasapi-enum-devices.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-enum-devices.c.h"
#include "libobs/audio-monitoring/win32/wasapi-monitoring-available.c.h"
