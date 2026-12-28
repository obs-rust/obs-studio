//! `obs_source_get_weak_source()` (`libobs/obs-source-get-weak.c.h`), over
//! the shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block;

/// # Safety
/// A non-NULL source is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_weak_source(source: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_weak(source) }.cast()
}
