//! The render state that GL keeps: culling, blending, the depth and stencil
//! tests of `libobs-opengl/gl-subsystem.c.h`. The numbers are the ones of the
//! enums of `libobs/graphics/graphics.h`; an unknown one gets the default of
//! the C.

use std::ffi::c_int;

use super::device::Device;
use super::gl::Gl;

/// `device_set_cull_mode`. The mode set before makes no call.
///
/// # Safety
/// The device is live, no other thread uses it, and its context is current.
pub unsafe fn set_cull_mode(_device: *mut Device, _mode: c_int) {
    todo!()
}

/// What can be on or off.
#[derive(Clone, Copy, Debug)]
pub enum Switch {
    Blending,
    DepthTest,
    StencilTest,
}

/// `device_enable_blending`, `device_enable_depth_test` and
/// `device_enable_stencil_test`
pub fn enable(_gl: Gl, _what: Switch, _on: bool) {
    todo!()
}

/// `device_enable_stencil_write`
pub fn enable_stencil_write(_gl: Gl, _on: bool) {
    todo!()
}

/// `device_enable_color`: red, green, blue, alpha.
pub fn enable_color(_gl: Gl, _on: [bool; 4]) {
    todo!()
}

/// `device_blend_function`
pub fn blend_function(_gl: Gl, _source: c_int, _destination: c_int) {
    todo!()
}

/// `device_blend_function_separate`: source and destination, for the color and
/// for alpha.
pub fn blend_function_separate(_gl: Gl, _color: [c_int; 2], _alpha: [c_int; 2]) {
    todo!()
}

/// `device_blend_op`
pub fn blend_op(_gl: Gl, _op: c_int) {
    todo!()
}

/// `device_depth_function`
pub fn depth_function(_gl: Gl, _test: c_int) {
    todo!()
}

/// `device_stencil_function`
pub fn stencil_function(_gl: Gl, _side: c_int, _test: c_int) {
    todo!()
}

/// `device_stencil_op`: when the stencil test fails, when the depth test
/// fails, and when both pass.
pub fn stencil_op(_gl: Gl, _side: c_int, _ops: [c_int; 3]) {
    todo!()
}
