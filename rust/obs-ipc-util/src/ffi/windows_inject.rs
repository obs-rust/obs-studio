//! `obs_gc_start_inject_helper()`, over [`crate::inject`] and
//! [`crate::platform::start_process`].

use crate::inject::{StartResult, command_line};
use crate::platform::start_process;
use std::ffi::{c_char, c_void};
use std::ptr;

// libobs, which `plugins/win-capture` links: the same path handling as the C.
unsafe extern "C" {
    fn os_get_abs_path_ptr(path: *const c_char) -> *mut c_char;
    fn os_utf8_to_wcs_ptr(text: *const c_char, len: usize, out: *mut *mut u16) -> usize;
    fn bfree(ptr: *mut c_void);
}

/// `path` made absolute and wide, without its NUL, as the C does it:
/// `os_get_abs_path_ptr()`, then `os_utf8_to_wcs_ptr()`. `None` where the C
/// is left with a NULL wide path.
///
/// # Safety
/// `path` is NULL or a NUL-terminated string.
unsafe fn absolute_wide(path: *const c_char) -> Option<Vec<u16>> {
    // SAFETY: NULL or a C string, per the contract; libobs takes NULL.
    let absolute = unsafe { os_get_abs_path_ptr(path) };
    let mut wide: *mut u16 = ptr::null_mut();
    // SAFETY: NULL or the C string libobs returned; `wide` is writable.
    unsafe { os_utf8_to_wcs_ptr(absolute, 0, &mut wide) };
    // SAFETY: NULL or libobs' bmalloc'd string, freed once.
    unsafe { bfree(absolute.cast()) };
    if wide.is_null() {
        return None;
    }
    let mut len = 0;
    // SAFETY: libobs returns a NUL-terminated wide string.
    while unsafe { *wide.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` characters before the NUL.
    let copy = unsafe { std::slice::from_raw_parts(wide, len) }.to_vec();
    // SAFETY: libobs' bmalloc'd string, freed once.
    unsafe { bfree(wide.cast()) };
    Some(copy)
}

/// `obs_gc_start_inject_helper()`: start `inject_path` with
/// `"<inject_path>" "<hook_dll>" <anti_cheat> <target_id>`, both paths made
/// absolute. On [`StartResult::Started`] `*process` is the helper's process
/// handle, which the caller closes; on [`StartResult::CreateFailed`]
/// `*error` is `GetLastError()`. Neither is written otherwise.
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
    // SAFETY: forwarded contract.
    let inject_path = unsafe { absolute_wide(inject_path) };
    // SAFETY: forwarded contract.
    let hook_dll = unsafe { absolute_wide(hook_dll) };
    let (Some(inject_path), Some(hook_dll)) = (inject_path, hook_dll) else {
        return StartResult::PathsNotConverted;
    };
    let Some(mut line) = command_line(&inject_path, &hook_dll, anti_cheat, target_id) else {
        return StartResult::NoCommandLine;
    };
    let mut application = inject_path;
    application.push(0);
    match start_process(&application, &mut line) {
        Ok(handle) => {
            if !process.is_null() {
                // SAFETY: writable, per the contract.
                unsafe { *process = handle };
            }
            StartResult::Started
        }
        Err(code) => {
            if !error.is_null() {
                // SAFETY: writable, per the contract.
                unsafe { *error = code };
            }
            StartResult::CreateFailed
        }
    }
}
