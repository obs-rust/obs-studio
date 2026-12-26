//! Drawing, clearing, the viewport and the projection: `device_draw` and what
//! goes with it in `libobs-opengl/gl-subsystem.c.h`.
//!
//! # Calls back into the module
//!
//! `device_draw` calls `gs_effect_update_params()`, which calls the exports
//! `gs_shader_set_val()` and `gs_shader_set_next_sampler()` of this module
//! before it returns. So [`draw`] takes a pointer to the device and holds no
//! reference to the device, a shader or a parameter during that call. It reads
//! the state of the device again afterwards, as the C does, except for the
//! vertex and index buffer, which the C reads before.
//!
//! The calls go through [`Scene`], so nothing else here can call libobs, and
//! the tests can call back what they like.

use std::ffi::{c_int, c_void};

use super::device::Device;

/// `struct matrix4`: four rows.
pub type Matrix = [[f32; 4]; 4];

/// What a draw needs from libobs.
#[derive(Clone, Copy)]
pub struct Scene {
    /// `gs_get_effect`
    pub effect: unsafe extern "C" fn() -> *mut c_void,
    /// `gs_effect_update_params`. Calls back into this module.
    pub update_params: unsafe extern "C" fn(*mut c_void),
    /// `gs_matrix_get`
    pub matrix: unsafe extern "C" fn(*mut c_void),
}

/// `struct gs_rect`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct gs_rect {
    pub x: c_int,
    pub y: c_int,
    pub cx: c_int,
    pub cy: c_int,
}

/// The matrices of a device.
#[derive(Default)]
pub struct Projection {
    pub current: Matrix,
    pub stack: Vec<Matrix>,
}

impl Projection {
    /// `device_projection_push`
    pub fn push(&mut self) {
        todo!()
    }

    /// `device_projection_pop`. Nothing if the stack is empty.
    pub fn pop(&mut self) {
        todo!()
    }
}

/// `struct gs_swap_chain`, as far as drawing needs it: the size of the window.
/// The window itself comes with `device_create`.
pub struct SwapChain {
    pub width: u32,
    pub height: u32,
}

/// `device_draw`
///
/// # Safety
/// For all functions here: a handle in the device is null or live, no two
/// threads use the device at once, and its context is current. No reference to
/// the device, its shaders or their parameters is held: see the module.
pub unsafe fn draw(_device: *mut Device, _scene: &Scene, _mode: c_int, _start: u32, _count: u32) {
    todo!()
}

/// `device_begin_scene`
///
/// # Safety
/// See [`draw`].
pub unsafe fn begin_scene(_device: *mut Device) {
    todo!()
}

/// `device_clear`
///
/// # Safety
/// See [`draw`]. `color` is live if the flags have `GS_CLEAR_COLOR`.
pub unsafe fn clear(
    _device: *mut Device,
    _flags: u32,
    _color: *const [f32; 4],
    _depth: f32,
    _stencil: u8,
) {
    todo!()
}

/// `device_set_viewport`
///
/// # Safety
/// See [`draw`].
pub unsafe fn set_viewport(_device: *mut Device, _rect: gs_rect) {
    todo!()
}

/// `device_set_scissor_rect`
///
/// # Safety
/// See [`draw`].
pub unsafe fn set_scissor(_device: *mut Device, _rect: Option<&gs_rect>) {
    todo!()
}

/// The sides of what is seen.
#[derive(Clone, Copy)]
pub struct Frustum {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub near: f32,
    pub far: f32,
}

impl Frustum {
    /// `device_ortho`
    pub fn ortho(self) -> Matrix {
        todo!()
    }

    /// `device_frustum`
    pub fn perspective(self) -> Matrix {
        todo!()
    }
}

/// `device_debug_marker_begin`. Nothing without the GL extension; the C then
/// calls a null pointer.
///
/// # Safety
/// See [`draw`]. `name` is a live C string.
pub unsafe fn marker_begin(_device: *mut Device, _name: *const std::ffi::c_char) {
    todo!()
}

/// `device_debug_marker_end`
///
/// # Safety
/// See [`draw`].
pub unsafe fn marker_end(_device: *mut Device) {
    todo!()
}
