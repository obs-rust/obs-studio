/* Unity group (BUILD.md): ported audio-monitoring/pulse/pulseaudio-wrapper.c
 * (ENABLE_PULSEAUDIO, Linux and FreeBSD). The C reference alone
 * (LIBOBS_PULSE_PORTED_SOURCES: the explicit C targets only); production
 * links the Rust port, obs-audio-monitoring::ffi::pulse_context. */

#include "libobs/build/libobs-pulse-wrapper.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h"
