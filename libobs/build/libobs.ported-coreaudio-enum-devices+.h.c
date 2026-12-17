/* Unity group (BUILD.md): the C reference of the CoreAudio monitor device
 * enumeration (#7068). The hybrid replaces both files with
 * rust/obs-audio-monitoring/src/coreaudio_enum_devices.rs and keeps only the
 * adapter group, libobs.rust-coreaudio-enum-devices. */

#include "libobs/build/libobs-ported-coreaudio-enum-devices.pch.h"

#include "libobs/audio-monitoring/osx/coreaudio-enum-devices.c.h"
#include "libobs/audio-monitoring/osx/coreaudio-monitoring-available.c.h"
