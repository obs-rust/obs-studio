/* Precompiled header (BUILD.md) for the plugins/win-capture unity group
 * win-capture.inject-helper-windows: the C start of the inject helper, which
 * the C backend compiles and the hybrid build replaces with Rust (#7695). C.
 * Every implementation file in it includes this header and nothing else. */

#pragma once

/* inject-helper-start.c */
#include <windows.h>
#include <util/bmem.h>
#include <util/platform.h>
#include "plugins/win-capture/inject-process-cmdline.h"
#include "plugins/win-capture/inject-helper-start.h"
