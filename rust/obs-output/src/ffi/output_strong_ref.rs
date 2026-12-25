//! `obs_output_release()` and `obs_output_get_ref()`
//! (`libobs/obs-output-strong-ref.c.h`), over the shared control block.
use core::ffi::c_void;
use obs_core::control_block::CoreCheck;
use obs_core::ffi::control_block;

/// # Safety
/// The caller gives up one strong reference to a non-NULL output; the last
/// one destroys it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_release(output: *mut c_void) {
    // SAFETY: inherited contract. Without a core check there is no warning.
    unsafe { control_block::release(output, CoreCheck::None, c"") }
}

/// # Safety
/// A non-NULL output is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_get_ref(output: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_ref(output) }
}
