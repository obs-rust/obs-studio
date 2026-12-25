//! `obs_canvas_release()` (`libobs/obs-canvas-release.c.h`), over the shared
//! control block.
use crate::control_block::CoreCheck;
use crate::ffi::control_block;
use core::ffi::c_void;

/// # Safety
/// The caller gives up one strong reference to a non-NULL canvas; the last
/// one destroys it.
/// Callers synchronize core shutdown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_release(canvas: *mut c_void) {
    // SAFETY: inherited contract.
    unsafe {
        control_block::release(
            canvas,
            CoreCheck::AfterNull,
            c"Tried to release a canvas when the OBS core is shut down!",
        );
    }
}
