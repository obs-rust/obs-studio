/* Unity group (BUILD.md): the C reference of the Windows WASAPI audio monitor
 * (#6800), built by the explicit C targets: both halves of the file, the
 * lifecycle half and the playback half. The hybrid build links the Rust ports
 * instead and keeps only the adapter, in the libobs.rust-wasapi-output
 * group. */

#include "libobs/build/libobs-ported-wasapi-output.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-monitor.c.h"
#include "libobs/audio-monitoring/win32/wasapi-output.c.h"
