/* Unity group (BUILD.md): the C half of the PulseAudio monitor device
 * enumeration (#7058). The libpulse callback and the call to the caller's
 * callback are steps here; the safe core in
 * rust/obs-audio-monitoring/src/pulse_enum_devices.rs decides which one runs
 * and in what order. */

#include "libobs/build/libobs-ported-pulse-enum-devices.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-enum-devices-adapter.c.h"
