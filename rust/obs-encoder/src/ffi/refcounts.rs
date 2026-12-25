//! `obs_encoder_release()`, `obs_encoder_get_ref()` and
//! `obs_weak_encoder_get_encoder()` (`libobs/obs-encoder-refcounts.c.h`), over
//! the shared control block.
use core::ffi::c_void;
use obs_core::control_block::CoreCheck;
use obs_core::ffi::control_block;

/// # Safety
/// The caller gives up one strong reference to a non-NULL encoder; the last
/// one destroys it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_release(encoder: *mut c_void) {
    // SAFETY: inherited contract. Without a core check there is no warning.
    unsafe { control_block::release(encoder, CoreCheck::None, c"") }
}

/// # Safety
/// A non-NULL encoder is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_ref(encoder: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_ref(encoder) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_encoder_get_encoder(weak: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::upgrade(weak.cast()) }
}
