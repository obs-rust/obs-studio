/* Unity group (BUILD.md): the C half of the CoreAudio monitor device
 * enumeration (#7068). Every Apple call, CFString conversion, allocation,
 * log and callback is a step here; the safe core in
 * rust/obs-audio-monitoring/src/coreaudio_enum_devices.rs decides which one
 * runs and in what order. */

#include "libobs/build/libobs-ported-coreaudio-enum-devices.pch.h"

#include "libobs/audio-monitoring/osx/coreaudio-enum-devices-adapter.c.h"
