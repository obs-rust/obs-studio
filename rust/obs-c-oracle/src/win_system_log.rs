//! Windows startup log over the same fixture as the Rust parity test.

use core::ffi::{c_char, c_int};

/// Host responses for `oracle/win_system_log_windows.c`. Registry slots follow
/// the five gaming features in log order, then the older Game Mode value.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fixture {
    pub major: i32,
    pub minor: i32,
    pub build: i32,
    pub revision: i32,
    pub physical: i32,
    pub logical: i32,
    pub total: u64,
    pub available: u64,
    pub emulated: bool,
    pub arm64: bool,
    pub b64: bool,
    pub status: [i32; 6],
    pub values: [u32; 6],
}

unsafe extern "C" {
    /// Reset the trace and run the original C log. Serialize calls because
    /// the C log stores the Windows version and build in file statics.
    pub fn oracle_wsl_run(fixture: *const Fixture);
    pub fn oracle_wsl_reset();
    /// Borrow this thread's NUL-terminated trace until the next reset or log.
    pub fn oracle_wsl_trace() -> *const c_char;
    /// Record the level, format string and formatted text of one log call.
    pub fn oracle_wsl_blog(level: c_int, fmt: *const c_char, ...);
}
