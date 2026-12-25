//! `obs_weak_object_expired()` (`libobs/obs-weak-object-expired.c.h`), over
//! the shared control block.
use crate::ffi::control_block;
use core::ffi::c_void;

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_object_expired(weak: *mut c_void) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::expired(weak.cast()) }
}
