/* Unity group (BUILD.md): the C reference of the PulseAudio audio monitor
 * (#7072), built by the explicit C targets. The hybrid build links the Rust
 * port instead and keeps only the adapter, in the libobs.rust-pulse-output
 * group. */

#include "libobs/build/libobs-ported-pulse-output.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-output.c.h"
