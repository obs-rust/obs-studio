//! Canvas references (`libobs/obs-canvas-ref.c.h`), over the shared control
//! block.
use crate::ffi::control_block::{self, ControlBlock};
use core::ffi::c_void;

/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_canvas_addref(weak: *mut ControlBlock) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_addref(weak) }
}

/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_canvas_release(weak: *mut ControlBlock) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_release(weak) }
}

/// # Safety
/// A non-NULL canvas is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_get_ref(canvas: *mut c_void) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::get_ref(canvas) }
}

/// # Safety
/// A non-NULL canvas is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_get_weak_canvas(canvas: *mut c_void) -> *mut ControlBlock {
    // SAFETY: inherited contract.
    unsafe { control_block::get_weak(canvas) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_canvas_get_canvas(weak: *mut ControlBlock) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::upgrade(weak) }
}
