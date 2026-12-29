/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Starting the inject helper process for game capture (#7695). The hybrid
 * build links the Rust start (rust/obs-ipc-util); the C backend compiles
 * inject-helper-start.c.h. The caller logs the failures. */

#pragma once

#include <stdbool.h>
#include <windows.h>

#ifdef __cplusplus
extern "C" {
#endif

enum obs_gc_inject_start_result {
	/* The helper runs; *process is its handle, which the caller closes. */
	OBS_GC_INJECT_STARTED = 0,
	/* A path was NULL, or did not become an absolute wide path. */
	OBS_GC_INJECT_PATHS_NOT_CONVERTED = 1,
	/* The command line could not be built (see inject-process-cmdline.h). */
	OBS_GC_INJECT_NO_COMMAND_LINE = 2,
	/* CreateProcessW failed; *error is its GetLastError(). */
	OBS_GC_INJECT_CREATE_FAILED = 3,
};

/* Starts `inject_path` (UTF-8) with the command line
 * `"<inject_path>" "<hook_dll>" <anti_cheat> <target_id>`, both paths made
 * absolute. `process` and `error` are written only for the results that name
 * them. */
enum obs_gc_inject_start_result obs_gc_start_inject_helper(const char *inject_path, const char *hook_dll,
							   bool anti_cheat, DWORD target_id, HANDLE *process,
							   DWORD *error);

#ifdef __cplusplus
}
#endif
