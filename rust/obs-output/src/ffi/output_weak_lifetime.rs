//! Weak output references (`libobs/obs-output-weak-lifetime.c.h`), over the
//! shared control block.
use core::ffi::c_void;
use obs_core::ffi::control_block::{self, ControlBlock};

/// # Safety
/// The caller holds a reference that keeps a non-NULL `weak` alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_output_addref(weak: *mut ControlBlock) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_addref(weak) }
}

/// # Safety
/// The caller gives up one weak reference to a non-NULL `weak`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_output_release(weak: *mut ControlBlock) {
    // SAFETY: inherited contract.
    unsafe { control_block::weak_release(weak) }
}

/// # Safety
/// A non-NULL output is alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_get_weak_output(output: *mut c_void) -> *mut ControlBlock {
    // SAFETY: inherited contract.
    unsafe { control_block::get_weak(output) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_output_get_output(weak: *mut ControlBlock) -> *mut c_void {
    // SAFETY: inherited contract.
    unsafe { control_block::upgrade(weak) }
}

/// # Safety
/// The caller's reference keeps a non-NULL `weak` alive throughout the call.
/// `output` is only compared.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_weak_output_references_output(
    weak: *mut ControlBlock,
    output: *mut c_void,
) -> bool {
    // SAFETY: inherited contract.
    unsafe { control_block::names(weak, output) }
}
