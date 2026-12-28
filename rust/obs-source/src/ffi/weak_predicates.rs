//! `obs_weak_source_expired()` and `obs_weak_source_references_source()`
//! (`libobs/obs-source-weak-predicates.c.h`), over the shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block;

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_source_expired(weak: *mut c_void) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::expired(weak.cast()) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
/// `source` is only compared.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_source_references_source(
    weak: *mut c_void,
    source: *mut c_void,
) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::names(weak.cast(), source) }
}
