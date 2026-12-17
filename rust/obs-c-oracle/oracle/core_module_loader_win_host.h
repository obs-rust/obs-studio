/* Test-only oracle host for libobs/obs-core-modules-loader-win.c.h (#7073):
 * the Windows core module loader with its absolute-path lookup, module table,
 * find and log replaced by fakes that record every call in order.
 *
 * Two translation units include this header: core_module_loader_win_windows.c
 * holds the fakes, the driver and the reference file under test, and
 * core_module_loader_win_adapter_windows.c compiles the adapter
 * (obs-core-modules-loader-win-adapter.c.h) the hybrid keeps. The renames
 * below are active for both TUs after the precompiled header, so the
 * adapter's calls resolve to the fakes here while the adapter's own
 * core_module_loader_* functions keep their names. */
#pragma once

/* The file's includes, in their own order (the adapter and the reference
 * include this pch themselves). */
#include "libobs/build/libobs-ported-core-module-loader-win.pch.h"

/* The steps the adapter calls, renamed for the oracle. They are renamed after
 * the precompiled header, so its declarations carry the real names and the
 * prototypes below are what both translation units see. */
#define os_get_abs_path_ptr oracle_core_module_loader_abs_path
#define find_core_module oracle_core_module_loader_find
#define blog oracle_core_module_loader_blog

char *oracle_core_module_loader_abs_path(const char *path);
bool oracle_core_module_loader_find(struct obs_runtime_module_info *info, obs_find_module_callback2_t callback,
				    void *data);
void oracle_core_module_loader_blog(int level, const char *format, ...);

/* ---- trace ---------------------------------------------------------- */

/* Every call the C makes that the Rust core also makes, in order. */
void oracle_core_module_loader_trace(const char *event);
size_t oracle_core_module_loader_trace_len(void);
const char *oracle_core_module_loader_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* One scenario per shape of the module table and of the find results. */
enum oracle_core_module_loader_scenario {
	ORACLE_CORE_MODULE_LOADER_ONE = 0,
	ORACLE_CORE_MODULE_LOADER_TWO = 1,
	ORACLE_CORE_MODULE_LOADER_STOPS_FIRST = 2,
	ORACLE_CORE_MODULE_LOADER_STOPS_SECOND = 3,
	ORACLE_CORE_MODULE_LOADER_EMPTY = 4,
};

/* Runs one scenario from a clean host and leaves the trace and counts
 * behind. */
void oracle_core_module_loader_run(int scenario);
/* How many times find_core_module() ran in the scenario. */
size_t oracle_core_module_loader_find_count(void);
/* How many times the error log ran in the scenario. */
size_t oracle_core_module_loader_log_count(void);
