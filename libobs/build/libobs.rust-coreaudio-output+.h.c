/* Unity group (BUILD.md): the C half of the CoreAudio audio monitor (#7071).
 * Every CoreAudio call, every libobs call and every field of
 * struct audio_monitor is a step here; the safe core in
 * rust/obs-audio-monitoring/src/coreaudio_output.rs decides which one runs
 * and in what order. */

#include "libobs/build/libobs-ported-coreaudio-output.pch.h"

#include "libobs/audio-monitoring/osx/coreaudio-output-adapter.c.h"
