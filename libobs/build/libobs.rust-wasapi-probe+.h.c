/* Unity group (BUILD.md): the C half of the Windows WASAPI audio monitor's
 * IAudioClient3 low-latency probe (#6800, unit B). The probe asks the client
 * for IAudioClient3, takes the engine's minimum shared-mode period and
 * initialises the shared stream at it, falling back to the legacy one-second
 * Initialize(); the safe core in rust/obs-audio-monitoring decides which of
 * those the stream gets, and this group's file makes the COM calls for it. */

#include "libobs/build/libobs-rust-wasapi-probe.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-probe.c.h"
