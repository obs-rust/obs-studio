//! `obs_weak_encoder_references_encoder()`
//! (`libobs/obs-weak-encoder-identity.c.h`), over the shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block;

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
/// `encoder` is only compared.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_encoder_references_encoder(
    weak: *mut c_void,
    encoder: *mut c_void,
) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::names(weak.cast(), encoder) }
}
