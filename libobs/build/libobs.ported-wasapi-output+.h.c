/* Unity group (BUILD.md): the C reference of the Windows WASAPI audio
 * monitor's lifecycle half (#6800), built by the explicit C targets. The
 * hybrid build links the Rust port instead; the playback half, which stays C,
 * is in the libobs.rust-wasapi-output group. */

#include "libobs/build/libobs-ported-wasapi-output.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-monitor.c.h"
