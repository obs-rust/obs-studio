/* Test-only oracle: the C start of game capture's inject helper
 * (plugins/win-capture/inject-helper-start.c.h, extracted after its
 * precompiled header by oracle.d/inject-helper-start-original.list),
 * unmodified, with its function renamed to oracle_* so it links next to the
 * Rust port (rust/obs-ipc-util, #7695). os_get_abs_path_ptr,
 * os_utf8_to_wcs_ptr and bfree resolve to the Rust libobs, as the Rust start
 * calls them too. Windows-only. */

#define obs_gc_start_inject_helper oracle_obs_gc_start_inject_helper

/* The precompiled header's includes
 * (plugins/win-capture/build/win-capture-inject-helper.pch.h). */
#include <windows.h>
#include "util/bmem.h"
#include "util/platform.h"
#include "plugins/win-capture/inject-process-cmdline.h"
#include "plugins/win-capture/inject-helper-start.h"

#include "inject-helper-start-original.inc"
