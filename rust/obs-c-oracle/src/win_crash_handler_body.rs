//! `oracle_*` driver of `oracle/win_crash_handler_body_windows.c`: the
//! original `libobs/obs-win-crash-handler.c.h` over fake DbgHelp, toolhelp,
//! registry and thread calls. Its report, call trace and flags are returned
//! after one scenario; the differential test compares them with the Rust
//! core. Windows-only.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    /// Runs one scenario (the wrapper's `SCENARIO_*` value): installs the
    /// filter through `initialize_crash_handler()` twice, then calls the
    /// exception handler and catches its `bcrash()`.
    pub fn oracle_win_crash_handler_body_run(scenario: u32);
    /// The report handed to `bcrash()` (NUL-terminated, `report_len` bytes).
    pub fn oracle_win_crash_handler_body_report() -> *const c_char;
    pub fn oracle_win_crash_handler_body_report_len() -> usize;
    /// The ordered calls the body made (NUL-terminated, `trace_len` bytes).
    pub fn oracle_win_crash_handler_body_trace() -> *const c_char;
    pub fn oracle_win_crash_handler_body_trace_len() -> usize;
    /// The exception handler's return value when it returned instead of
    /// calling `bcrash()`.
    pub fn oracle_win_crash_handler_body_return_value() -> c_int;
    /// Whether `bcrash()` was reached.
    pub fn oracle_win_crash_handler_body_bcrash_called() -> c_int;
    /// The body's `inside_handler` after the scenario.
    pub fn oracle_win_crash_handler_body_inside() -> c_int;
    /// How many times the filter was installed.
    pub fn oracle_win_crash_handler_body_install_count() -> c_int;
}
