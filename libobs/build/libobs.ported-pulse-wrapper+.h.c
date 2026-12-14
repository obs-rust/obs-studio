/* Unity group (BUILD.md): ported audio-monitoring/pulse/pulseaudio-wrapper.c
 * (ENABLE_PULSEAUDIO, Linux and FreeBSD). The C reference alone, against the
 * same precompiled header as libobs.pulse-wrapper, so the oracle and the C
 * tests build it (LIBOBS_PULSE_PORTED_SOURCES: the explicit C targets only;
 * production links the Rust port through libobs.pulse-wrapper). */

#include "libobs/build/libobs-pulse-wrapper.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-wrapper.c.h"
