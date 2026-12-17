/* Unity group (BUILD.md): the C half of the Windows WASAPI audio monitor
 * (#6800) that the hybrid keeps. The adapter answers the steps of the two safe
 * cores, rust/obs-audio-monitoring/src/wasapi_monitor.rs and
 * wasapi_playback.rs, over struct audio_monitor and struct wasapi_playback,
 * which never cross into Rust; both halves of the file are Rust. */

#include "libobs/build/libobs-ported-wasapi-output.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-adapter.c.h"
