//! `oracle_*` build of `libobs/obs-core-modules-loader-win.c.h` (#7073):
//! the Windows core module loader over the fake host of
//! oracle/core_module_loader_win_windows.c: the unmodified C compiled with its
//! `load_core_modules()` and its file system, module table and log calls
//! renamed, so it can link next to the Rust shims. The adapter the hybrid
//! keeps is compiled from oracle/core_module_loader_win_adapter_windows.c, so
//! its path, find and log steps run against the same fakes and land in the
//! same trace.
//!
//! One driver, `oracle_core_module_loader_run()`, runs one scenario from a
//! clean host and leaves the ordered trace and the find and log counts behind
//! for the parity test.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one `enum oracle_core_module_loader_scenario` from a clean host
    /// and leaves the trace and counts behind.
    pub fn oracle_core_module_loader_run(scenario: c_int);
    /// How many steps the scenario recorded.
    pub fn oracle_core_module_loader_trace_len() -> usize;
    /// The `index`th step; a NUL-terminated string.
    pub fn oracle_core_module_loader_trace_at(index: usize) -> *const c_char;
    /// How many times `find_core_module` was called.
    pub fn oracle_core_module_loader_find_count() -> usize;
    /// How many times the error log was called.
    pub fn oracle_core_module_loader_log_count() -> usize;
}

/// `enum oracle_core_module_loader_scenario` in
/// oracle/core_module_loader_win_host.h: one module, found.
pub const CORE_MODULE_LOADER_ONE: c_int = 0;
/// Two modules, both found.
pub const CORE_MODULE_LOADER_TWO: c_int = 1;
/// Two modules; the first is not found.
pub const CORE_MODULE_LOADER_STOPS_FIRST: c_int = 2;
/// Two modules; the second is not found.
pub const CORE_MODULE_LOADER_STOPS_SECOND: c_int = 3;
/// No modules in the table.
pub const CORE_MODULE_LOADER_EMPTY: c_int = 4;
