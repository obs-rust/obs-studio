/* Unity group (BUILD.md): the C half of how the Windows WASAPI audio monitor
 * initialises its stream (#6800, unit B). The safe core in
 * rust/obs-audio-monitoring chooses the buffer, and this group's file makes the
 * COM call for it. */

#include "libobs/build/libobs-rust-wasapi-probe.pch.h"

#include "libobs/audio-monitoring/win32/wasapi-output-probe.c.h"
