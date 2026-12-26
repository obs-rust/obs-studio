//! The texture units: `device_load_texture`, `device_load_samplerstate` and
//! what goes with them in `libobs-opengl/gl-subsystem.c.h`. A stub.

use super::gl::Gl;
use super::samplers::SamplerState;

pub struct Units {
    /// For a texture that the shader reads without a sampler. Null until the
    /// device made it.
    pub raw_sampler: *mut SamplerState,
}

impl Units {
    pub fn new(_gl: Gl) -> Self {
        Self {
            raw_sampler: std::ptr::null_mut(),
        }
    }
}
