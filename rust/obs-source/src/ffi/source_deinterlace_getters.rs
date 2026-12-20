//! C ABI over borrowed fields, without mirroring the private source layout.

use crate::deinterlace_getters;
use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use core::sync::atomic::{AtomicI32, AtomicI64, Ordering};

#[repr(C)]
pub struct DeinterlaceFields {
    /// Atomic storage: [`load_mode`].
    pub mode: *const c_long,
    pub top_first: *const bool,
}

unsafe extern "C" {
    fn obs_source_deinterlace_fields(source: *const c_void) -> DeinterlaceFields;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `(enum obs_deinterlace_mode)os_atomic_load_long(mode)`, as the enum's
/// 32 bits.
///
/// # Safety
/// `mode` is the `deinterlace_mode` of a live source. Concurrent C
/// accesses must also be atomic.
pub unsafe fn load_mode(mode: *const c_long) -> u32 {
    if size_of::<c_long>() == size_of::<i64>() {
        // SAFETY: live, aligned 64-bit C long, accessed atomically by C too.
        unsafe { AtomicI64::from_ptr(mode.cast_mut().cast()) }.load(Ordering::SeqCst) as u32
    } else {
        // SAFETY: live, aligned 32-bit C long, accessed atomically by C too.
        unsafe { AtomicI32::from_ptr(mode.cast_mut().cast()) }.load(Ordering::SeqCst) as u32
    }
}

fn null_log(function: &'static CStr, parameter: &'static CStr) {
    // SAFETY: the format and its two string arguments are NUL terminated.
    unsafe {
        blog(
            400,
            c"%s: Null '%s' parameter".as_ptr(),
            function.as_ptr(),
            parameter.as_ptr(),
        );
    }
}

/// # Safety
/// A non-null source must be live. The mode is loaded atomically (#7385).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_deinterlace_mode(source: *const c_void) -> u32 {
    // SAFETY: the adapter only returns borrowed addresses, or NULL fields.
    let fields = unsafe { obs_source_deinterlace_fields(source) };
    let mode = (!fields.mode.is_null()).then(|| {
        // SAFETY: the live source's field; only it is read.
        unsafe { load_mode(fields.mode) }
    });
    deinterlace_getters::mode(mode, null_log)
}

/// # Safety
/// A non-null source must be live, with its field order readable under the
/// same synchronization required by the original C getter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_deinterlace_field_order(source: *const c_void) -> u32 {
    // SAFETY: the adapter only returns borrowed addresses, or NULL fields.
    let fields = unsafe { obs_source_deinterlace_fields(source) };
    // SAFETY: only the requested field is read; the source stays live.
    deinterlace_getters::field_order(unsafe { fields.top_first.as_ref() }.copied(), null_log)
}
