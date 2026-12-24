//! `obs_weak_source_addref()` and `obs_weak_source_release()`
//! (`libobs/obs-source-weak-refs.c.h`), over the shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block;

/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_source_addref(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_addref(weak.cast()) }
}

/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_source_release(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_release(weak.cast()) }
}
