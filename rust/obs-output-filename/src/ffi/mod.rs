//! C ABI for the frontend (#6114), declared in
//! `frontend/utility/output-filename-format.h` and
//! `frontend/utility/output-filename-reserve.h`. It converts types and calls
//! the safe core; there is no logic here.
//!
//! Compiled by the separate `obs-output-filename-ffi` crate, so the safe
//! core's Rust test binary does not have to resolve the C allocators these
//! shims reference (`obs-preflight-ffi` splits the same way).

use std::ffi::{CStr, c_char};
use std::ptr;

use crate::platform;
use crate::{format_filename, release, reserve};

unsafe extern "C" {
    fn malloc(size: usize) -> *mut std::ffi::c_void;
    fn bmalloc(size: usize) -> *mut std::ffi::c_void;
    fn bfree(ptr: *mut std::ffi::c_void);
}

/// `bytes` plus a NUL, from `malloc`; the C frees it with `free()`. Null when
/// the allocation fails.
fn alloc_c(bytes: &[u8]) -> *mut c_char {
    let size = bytes.len() + 1;
    // SAFETY: a plain allocation of `size` bytes, written just below.
    let out = unsafe { malloc(size) }.cast::<u8>();
    if out.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `out` holds `size` bytes; the copy stays inside it.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    out.cast()
}

/// `bytes` plus a NUL, from libobs `bmalloc`; the C frees it with `bfree()`.
/// Null when the allocation fails.
fn alloc_bstr(bytes: &[u8]) -> *mut c_char {
    let size = bytes.len() + 1;
    // SAFETY: a plain allocation of `size` bytes, written just below.
    let out = unsafe { bmalloc(size) }.cast::<u8>();
    if out.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `out` holds `size` bytes; the copy stays inside it.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    out.cast()
}

/// Frees a string from [`alloc_bstr`]; null is ignored.
///
/// # Safety
/// `ptr` is null or from [`alloc_bstr`], freed once.
unsafe fn free_bstr(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: the caller promises it is from `bmalloc`.
        unsafe { bfree(ptr.cast()) };
    }
}

/// The owner of a file reserved for an output that starts later than its
/// name is chosen (`struct output_filename_reservation`). Zero-initialise it.
#[repr(C)]
pub struct OutputFilenameReservation {
    path: *mut c_char,
}

// The C header's `struct output_filename_reservation` is one `char *path`.
const _: () = {
    assert!(std::mem::size_of::<OutputFilenameReservation>() == std::mem::size_of::<*mut c_char>());
    assert!(
        std::mem::align_of::<OutputFilenameReservation>() == std::mem::align_of::<*mut c_char>()
    );
    assert!(std::mem::offset_of!(OutputFilenameReservation, path) == 0);
};

/// A C string as bytes; null is none.
///
/// # Safety
/// `text` is null or a NUL-terminated string.
unsafe fn bytes<'a>(text: *const c_char) -> Option<&'a [u8]> {
    if text.is_null() {
        None
    } else {
        // SAFETY: the caller passes a NUL-terminated string.
        Some(unsafe { CStr::from_ptr(text) }.to_bytes())
    }
}

/// The format string's file name, owned by the caller and freed with
/// `free()`. Null only when memory runs out.
///
/// # Safety
/// Every argument is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_format(
    format: *const c_char,
    prefix: *const c_char,
    suffix: *const c_char,
) -> *mut c_char {
    // SAFETY: as the caller promises.
    let format = unsafe { bytes(format) }.unwrap_or_default();
    // SAFETY: as the caller promises.
    let prefix = unsafe { bytes(prefix) }.unwrap_or_default();
    // SAFETY: as the caller promises.
    let suffix = unsafe { bytes(suffix) }.unwrap_or_default();
    alloc_c(&format_filename(format, prefix, suffix))
}

/// Reserves and returns the file to write, owned by the caller and freed with
/// `bfree()`; null only when `path` is null. `*reserved` says whether this
/// call created it.
///
/// # Safety
/// `path` is null or a NUL-terminated string; `reserved` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_reserve(
    path: *const c_char,
    no_space: bool,
    overwrite: bool,
    reserved: *mut bool,
) -> *mut c_char {
    // SAFETY: as the caller promises.
    if let Some(out) = unsafe { reserved.as_mut() } {
        *out = false;
    }
    // SAFETY: as the caller promises.
    let Some(path) = (unsafe { bytes(path) }) else {
        return ptr::null_mut();
    };
    let (name, created) = reserve(&platform::RealFiles, path, no_space, overwrite);
    // SAFETY: as the caller promises.
    if let Some(out) = unsafe { reserved.as_mut() } {
        *out = created;
    }
    alloc_bstr(&name)
}

/// Removes `path` if it is still empty. Null is ignored.
///
/// # Safety
/// `path` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_release(path: *const c_char) {
    // SAFETY: as the caller promises.
    release(&platform::RealFiles, unsafe { bytes(path) });
}

/// Cancels whatever the reservation holds.
///
/// # Safety
/// `reservation` is null or a live reservation.
unsafe fn cancel(reservation: *mut OutputFilenameReservation) {
    // SAFETY: as the caller promises.
    let Some(reservation) = (unsafe { reservation.as_mut() }) else {
        return;
    };
    if reservation.path.is_null() {
        return;
    }
    // SAFETY: the held path is a live NUL-terminated string.
    let held = unsafe { CStr::from_ptr(reservation.path) };
    release(&platform::RealFiles, Some(held.to_bytes()));
    // SAFETY: from `alloc_bstr`, freed once.
    unsafe { free_bstr(reservation.path) };
    reservation.path = ptr::null_mut();
}

/// Takes over `path`, a file `output_filename_reserve()` created (null or
/// empty when it created none). A reservation still held from an earlier
/// attempt is cancelled first.
///
/// # Safety
/// `reservation` is null or a live reservation; `path` is null or a
/// NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_reservation_hold(
    reservation: *mut OutputFilenameReservation,
    path: *const c_char,
) {
    // SAFETY: as the caller promises.
    unsafe { cancel(reservation) };
    // SAFETY: as the caller promises.
    let (Some(reservation), Some(path)) = (unsafe { reservation.as_mut() }, unsafe { bytes(path) })
    else {
        return;
    };
    if !path.is_empty() {
        reservation.path = alloc_bstr(path);
    }
}

/// The output has started and owns the file now: it is kept.
///
/// # Safety
/// `reservation` is null or a live reservation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_reservation_hand_over(
    reservation: *mut OutputFilenameReservation,
) {
    // SAFETY: as the caller promises.
    let Some(reservation) = (unsafe { reservation.as_mut() }) else {
        return;
    };
    // SAFETY: from `alloc_bstr`, freed once.
    unsafe { free_bstr(reservation.path) };
    reservation.path = ptr::null_mut();
}

/// The output never started: the file is removed if it is still empty.
///
/// # Safety
/// `reservation` is null or a live reservation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn output_filename_reservation_cancel(
    reservation: *mut OutputFilenameReservation,
) {
    // SAFETY: as the caller promises.
    unsafe { cancel(reservation) };
}
