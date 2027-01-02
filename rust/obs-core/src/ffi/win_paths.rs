//! Private Windows hooks used by module discovery and obs_find_data_file.
#![cfg(windows)]

use core::ffi::c_char;
use core::ptr;
use obs_util::platform::windows::host;

use super::module_paths::{bstrdup, bytes};
use crate::win_paths;

#[unsafe(no_mangle)]
pub extern "C" fn get_module_extension() -> *const c_char {
    win_paths::module_extension().as_ptr()
}

/// # Safety
/// `file` must be null or a live NUL-terminated string. A non-null result
/// belongs to the caller and must be freed with `bfree`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn find_libobs_data_file(file: *const c_char) -> *mut c_char {
    // SAFETY: the caller supplies the string for this call. Like dstr_cat,
    // append nothing for a null pointer.
    let file = unsafe { bytes(file) }.unwrap_or_default();
    win_paths::find_libobs_data_file(file, host::file_exists, |prefix| {
        Some(host::executable_path_ptr(prefix))
    })
    .as_deref()
    .map_or(ptr::null_mut(), bstrdup)
}
