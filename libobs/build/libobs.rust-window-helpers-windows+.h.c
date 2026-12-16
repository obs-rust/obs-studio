/* Unity group (BUILD.md): the hybrid C adapter for the Rust window helpers
 * port. The C unit is dropped from the hybrid build; this adapter keeps the
 * obs_property_* / obs_data_* calls in C, where obs-properties lives. */

#include "libobs/build/libobs-ported-window-helpers-windows.pch.h"

#include "libobs/util/windows/window-helpers-adapter.c.h"
