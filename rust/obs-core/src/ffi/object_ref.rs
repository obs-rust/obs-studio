//! `obs_object_get_ref()` and `obs_object_release()`
//! (`libobs/obs-object-ref.c.h`), over the shared control block.
use crate::control_block::CoreCheck;
use crate::ffi::control_block;
use core::ffi::c_void;

/// # Safety
/// A non-NULL object is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_object_get_ref(object: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_ref(object) }
}

/// # Safety
/// The caller gives up one strong reference to a non-NULL object; the last
/// one destroys it.
/// Callers synchronize core shutdown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_object_release(object: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe {
        control_block::release(
            object,
            CoreCheck::BeforeNull,
            c"Tried to release an object when the OBS core is shut down!",
        );
    }
}
