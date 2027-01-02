//! C ABI for `libobs/obs-encoder-roi-state.c.h`: two reads without the ROI mutex,
//! as in C, through the owner of the regions ([`super::encoder_regions`], #7706).
use super::encoder_regions::{peek_changes, peek_len};
use crate::encoder_roi_state;
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;

unsafe extern "C" {
    fn blog(level: c_int, format: *const c_char, ...);
}

/// # Safety
/// A non-null encoder must remain live and its ROI count readable during this
/// call, with the same synchronization the original C getter requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_has_roi(encoder: *const c_void) -> bool {
    // SAFETY: a live encoder (caller contract).
    let len = NonNull::new(encoder.cast_mut()).map(|encoder| unsafe { peek_len(encoder) });
    encoder_roi_state::has_roi(len, || {
        // SAFETY: static NUL-terminated format without conversion arguments.
        unsafe {
            blog(
                400,
                c"obs_encoder_has_roi: Null 'encoder' parameter".as_ptr(),
            )
        };
    })
}

/// # Safety
/// A non-null encoder must remain live and its ROI increment readable during
/// this call, with the original C getter's synchronization requirements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_roi_increment(encoder: *const c_void) -> u32 {
    // SAFETY: a live encoder (caller contract).
    let changes = NonNull::new(encoder.cast_mut()).map(|encoder| unsafe { peek_changes(encoder) });
    encoder_roi_state::roi_increment(changes, || {
        // SAFETY: static NUL-terminated format without conversion arguments.
        unsafe {
            blog(
                400,
                c"obs_encoder_get_roi_increment: Null 'encoder' parameter".as_ptr(),
            )
        };
    })
}
