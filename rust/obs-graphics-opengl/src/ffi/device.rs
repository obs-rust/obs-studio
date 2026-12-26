//! The device behind a `gs_device_t`: `struct gs_device` of
//! `libobs-opengl/gl-subsystem.h`, with the fields the ported parts use.
//! `device_create` does not make one yet.

use super::buffers::{IndexBuffer, VertexBuffer};
use super::gl::Gl;
use super::shaders::{Programs, Shader};
use super::timers::TimerChains;
use super::units::Units;

/// `enum copy_type`: how the driver copies between textures.
#[derive(Clone, Copy)]
pub enum CopyMethod {
    Arb,
    Nv,
    Framebuffer,
}

pub struct Device {
    pub gl: Gl,
    pub copy_method: CopyMethod,
    /// `timer_chain` and the fields that go with it. `None` when timers are
    /// pairs of timestamps.
    pub chains: Option<TimerChains>,
    /// The buffers of the next draw. The caller of the graphics API keeps them
    /// alive while they are loaded.
    pub vertex_buffer: *mut VertexBuffer,
    pub index_buffer: *mut IndexBuffer,
    /// The shaders of the next draw. A shader unloads itself when it is
    /// destroyed.
    pub vertex_shader: *mut Shader,
    pub pixel_shader: *mut Shader,
    /// All shaders, in a program or not. A shader leaves it when it is
    /// destroyed.
    pub shaders: Vec<*mut Shader>,
    pub programs: Programs,
    pub units: Units,
}

impl Device {
    /// `chained_timers`: measure with a chain of `GL_TIME_ELAPSED` queries,
    /// for a driver without timestamp queries.
    pub fn new(gl: Gl, chained_timers: bool, copy_method: CopyMethod) -> Self {
        Self {
            gl,
            copy_method,
            chains: chained_timers.then(TimerChains::default),
            vertex_buffer: std::ptr::null_mut(),
            index_buffer: std::ptr::null_mut(),
            vertex_shader: std::ptr::null_mut(),
            pixel_shader: std::ptr::null_mut(),
            shaders: Vec::new(),
            programs: Programs::default(),
            units: Units::new(gl),
        }
    }
}
