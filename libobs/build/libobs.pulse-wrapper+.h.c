/* Unity group (BUILD.md): the PulseAudio context and stream adapters
 * (ENABLE_PULSEAUDIO, Linux and FreeBSD). audio-monitoring/pulse/
 * pulseaudio-wrapper-fields.c.h alone, so it can be swapped without the rest
 * of libobs.pulse: the wrapper's decisions are Rust
 * (obs-audio-monitoring::pulse_context) and this file is its adapter, the
 * only place the pa_* calls and the mainloop thunks live. */

#include "libobs/build/libobs-pulse-wrapper.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-wrapper-fields.c.h"
