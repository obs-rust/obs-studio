/* Unity group (BUILD.md): the C half of the PulseAudio audio monitor (#7072)
 * that the hybrid keeps. The adapter answers the steps of the safe core,
 * rust/obs-audio-monitoring/src/pulse_output.rs, over struct audio_monitor,
 * which never crosses into Rust; the file is Rust. */

#include "libobs/build/libobs-ported-pulse-output.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-output-adapter.c.h"
