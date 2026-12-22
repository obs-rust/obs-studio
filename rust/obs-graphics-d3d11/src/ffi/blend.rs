//! Blend state behind `device_blend_function`,
//! `device_blend_function_separate` and `device_blend_op`: the C backend's
//! `BlendState` (`libobs-d3d11/d3d11-subsystem.hpp:848-876`) and the three
//! setters (`libobs-d3d11/d3d11-subsystem.cpp.hpp:2633-2670`). No D3D blend
//! object is created here; `UpdateBlendState` / `AddBlendState` belong to the
//! draw/state-commit slice.

use super::d3d11;
use super::exports::{gs_blend_op_type, gs_blend_type, gs_device_t};

pub use crate::boot_path_pure::BlendState;

/// `device_blend_function` (`d3d11-subsystem.cpp.hpp:2633-2645`): sets
/// `blend_state_changed` only when a factor changed. A NULL handle is a
/// no-op (C dereferences it).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
pub(crate) unsafe fn set_function(
    device: *mut gs_device_t,
    src: gs_blend_type,
    dest: gs_blend_type,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: per the contract above.
    let state = unsafe { d3d11::state(device) };
    if state.blend_state.set_function(src, dest) {
        state.blend_state_changed = true;
    }
}

/// `device_blend_function_separate` (`d3d11-subsystem.cpp.hpp:2647-2660`):
/// sets `blend_state_changed` only when a factor changed. A NULL handle is a
/// no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
pub(crate) unsafe fn set_function_separate(
    device: *mut gs_device_t,
    src_c: gs_blend_type,
    dest_c: gs_blend_type,
    src_a: gs_blend_type,
    dest_a: gs_blend_type,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: per the contract above.
    let state = unsafe { d3d11::state(device) };
    if state
        .blend_state
        .set_function_separate(src_c, dest_c, src_a, dest_a)
    {
        state.blend_state_changed = true;
    }
}

/// `device_blend_op` (`d3d11-subsystem.cpp.hpp:2662-2670`): sets
/// `blend_state_changed` only when the op changed. A NULL handle is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
pub(crate) unsafe fn set_op(device: *mut gs_device_t, op: gs_blend_op_type) {
    if device.is_null() {
        return;
    }
    // SAFETY: per the contract above.
    let state = unsafe { d3d11::state(device) };
    if state.blend_state.set_op(op) {
        state.blend_state_changed = true;
    }
}
