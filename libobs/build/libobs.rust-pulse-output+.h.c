/* Unity group (BUILD.md): the PulseAudio audio monitor (#7072) while its
 * adapter and C reference compile together. The adapter answers the steps of
 * the safe core, rust/obs-audio-monitoring/src/pulse_output.rs, over
 * struct audio_monitor, which never crosses into Rust; until the Rust shims
 * land the reference file is compiled here too and the next commit moves it
 * to its own ported group. */

#include "libobs/build/libobs-ported-pulse-output.pch.h"

#include "libobs/audio-monitoring/pulse/pulseaudio-output-adapter.c.h"
#include "libobs/audio-monitoring/pulse/pulseaudio-output.c.h"
