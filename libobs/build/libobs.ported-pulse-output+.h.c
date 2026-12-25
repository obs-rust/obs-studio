/* Unity group (BUILD.md): the C reference of the PulseAudio audio monitor
 * (#7072), built by the explicit C targets: the monitor and the adapter that
 * owns its fields. The hybrid build links the Rust port of both instead
 * (#7711). */

#include "libobs/build/libobs-ported-pulse-output.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-output-adapter.c.h"
#include "libobs/audio-monitoring/pulse/pulseaudio-output.c.h"
