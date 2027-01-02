//! The functions of `media-playback/open-options.h`, which `media.c.h` and
//! `network-timeout.c.h` call in the hybrid build; see
//! [`crate::open_options`].
//!
//! # Safety
//!
//! A `path` is NULL or a NUL-terminated string, valid for the call.

use core::ffi::{CStr, c_char, c_int};

use crate::open_options::{OpenOptions, SeekPlan, is_rtsp, open_options, seek_plan};

/// The bytes of a C string, `None` for NULL.
///
/// # Safety
///
/// See the [module](self).
unsafe fn path_bytes<'a>(path: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the module's contract.
    (!path.is_null()).then(|| unsafe { CStr::from_ptr(path) }.to_bytes())
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_open_options(
    path: *const c_char,
    is_local_file: bool,
    buffering: c_int,
) -> OpenOptions {
    // SAFETY: the module's contract.
    open_options(unsafe { path_bytes(path) }, is_local_file, buffering)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_open_is_rtsp(path: *const c_char) -> bool {
    // SAFETY: the module's contract.
    is_rtsp(unsafe { path_bytes(path) })
}

#[unsafe(no_mangle)]
pub extern "C" fn mp_seek_plan(has_duration: bool, exact: bool) -> SeekPlan {
    seek_plan(has_duration, exact)
}
