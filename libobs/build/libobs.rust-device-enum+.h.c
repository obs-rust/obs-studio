/* Unity group (BUILD.md): the C half of the graphics device enumeration
 * (#7145). Every DXGI call is a device_enum_* step here; the safe core in
 * rust/obs-util/src/device_enum.rs decides which one runs and in what
 * order. */

#include "libobs/build/libobs-ported-device-enum.pch.h"

#include "libobs/util/windows/device-enum-adapter.c.h"
