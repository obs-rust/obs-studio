/* Unity group (BUILD.md): the hybrid C adapter for the Rust window metadata
 * port. The C unit is dropped from the hybrid build; this adapter keeps the
 * obfuscated OpenProcess lookup in C. */

#include "libobs/build/libobs-ported-window-helpers-metadata-windows.pch.h"

#include "libobs/util/windows/window-helpers-metadata-adapter.c.h"
