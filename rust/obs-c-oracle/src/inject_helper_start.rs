//! The C start of game capture's inject helper
//! (`plugins/win-capture/inject-helper-start.c.h`), compiled under an
//! `oracle_` name by `oracle/inject_helper_start_windows.c`, for the Tier 3
//! tests of `rust/obs-ipc-util` (#7695). Windows-only.

use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// The original `obs_gc_start_inject_helper()`: returns an
    /// `enum obs_gc_inject_start_result`.
    pub fn oracle_obs_gc_start_inject_helper(
        inject_path: *const c_char,
        hook_dll: *const c_char,
        anti_cheat: bool,
        target_id: u32,
        process: *mut *mut c_void,
        error: *mut u32,
    ) -> i32;
}
