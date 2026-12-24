//! Weak `obs_object_t` references (`libobs/obs-weak-object-refs.c.h`), over
//! the shared control block.
use crate::ffi::control_block;
use core::ffi::c_void;

/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_object_addref(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_addref(weak.cast()) }
}

/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_object_release(weak: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_release(weak.cast()) }
}

/// # Safety
/// A non-NULL object is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_object_get_weak_object(object: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_weak(object) }.cast()
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_object_get_object(weak: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::upgrade(weak.cast()) }
}
