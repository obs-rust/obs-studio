//! `obs_gc_start_inject_helper()`: RED stub (#7695), the port follows.

use crate::inject::StartResult;
use std::ffi::{c_char, c_void};

/// `obs_gc_start_inject_helper()`: RED stub.
///
/// # Safety
/// `inject_path` and `hook_dll` are NULL or NUL-terminated strings;
/// `process` and `error` are NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_gc_start_inject_helper(
    inject_path: *const c_char,
    hook_dll: *const c_char,
    anti_cheat: bool,
    target_id: u32,
    process: *mut *mut c_void,
    error: *mut u32,
) -> StartResult {
    let _ = (inject_path, hook_dll, anti_cheat, target_id, process, error);
    StartResult::CreateFailed
}
