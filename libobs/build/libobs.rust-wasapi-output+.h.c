/* Unity group (BUILD.md): the C halves of the Windows WASAPI audio monitor
 * (#6800) that the hybrid keeps. The playback path resamples the source's
 * audio and writes it to the device; the adapter answers the steps of the
 * safe core in rust/obs-audio-monitoring/src/wasapi_monitor.rs over struct
 * audio_monitor, which never crosses into Rust. */

#include "libobs/build/libobs-ported-wasapi-output.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-adapter.c.h"
#include "libobs/audio-monitoring/win32/wasapi-output.c.h"
