//! Weak encoder references (`libobs/obs-encoder-weak-refs.c.h`), over the
//! shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block;

/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_encoder_addref(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_addref(weak.cast()) }
}

/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_encoder_release(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_release(weak.cast()) }
}

/// # Safety
/// A non-NULL encoder is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_weak_encoder(encoder: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_weak(encoder) }.cast()
}
