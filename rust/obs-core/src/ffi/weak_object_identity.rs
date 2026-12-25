//! `obs_weak_object_references_object()`
//! (`libobs/obs-weak-object-identity.c.h`), over the shared control block.
use crate::ffi::control_block;
use core::ffi::c_void;

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
/// `object` is only compared.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_object_references_object(
    weak: *mut c_void,
    object: *mut c_void,
) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::names(weak.cast(), object) }
}
