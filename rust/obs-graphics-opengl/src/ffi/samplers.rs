//! Sampler states: `device_samplerstate_create` and what it calls in
//! `libobs-opengl/gl-subsystem.c.h`. Loading one onto a texture unit comes
//! with the shaders.

use std::ffi::{c_int, c_uint};

use super::device::Device;
use super::gl::{self, Gl, SamplerName};
use super::host::{self, LOG_DEBUG};

/// `struct gs_sampler_info`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct gs_sampler_info {
    pub filter: c_int,
    pub address_u: c_int,
    pub address_v: c_int,
    pub address_w: c_int,
    pub max_anisotropy: c_int,
    pub border_color: u32,
}

/// `struct gs_sampler_state`
pub struct SamplerState {
    _name: SamplerName,
}

/// `convert_filter`: the filters for a smaller and for a larger image.
fn filters(filter: c_int) -> (c_int, c_int) {
    todo!()
}

/// `convert_address_mode`
fn address_mode(mode: c_int) -> c_int {
    todo!()
}

/// The part of `convert_sampler_info` for the anisotropy: it stays within what
/// the driver can do.
fn anisotropy(gl: Gl, wanted: c_int) -> c_int {
    todo!()
}

impl SamplerState {
    fn new(gl: Gl, info: &gs_sampler_info) -> Option<Self> {
        todo!()
    }
}

/// Null if GL reports an error for the new object.
///
/// # Safety
/// For all functions here: `device` is live, no two threads use it at once,
/// its context is current, and it outlives its samplers. `info` is live.
pub unsafe fn samplerstate_create(
    device: *mut Device,
    info: *const gs_sampler_info,
) -> *mut SamplerState {
    todo!()
}

/// # Safety
/// See [`samplerstate_create`]. The handle is no longer live after this.
pub unsafe fn samplerstate_destroy(sampler: *mut SamplerState) {
    todo!()
}
