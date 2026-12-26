//! The device behind a `gs_device_t`: `struct gs_device` of
//! `libobs-opengl/gl-subsystem.h`, with the fields the ported parts use.
//! `device_create` does not make one yet.

use std::ffi::c_int;

use super::buffers::{IndexBuffer, VertexBuffer};
use super::drawing::{Projection, SwapChain, gs_rect};
use super::gl::{Gl, VertexArray};
use super::shaders::{Programs, Shader};
use super::targets::Target;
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
    /// What the next draw goes to.
    pub target: Target,
    /// Used when there is no target. Null without one.
    pub swap: *mut SwapChain,
    pub projection: Projection,
    pub viewport: gs_rect,
    /// `enum gs_cull_mode`
    pub cull_mode: c_int,
    /// For a draw without a vertex buffer: GL needs an array then too.
    pub empty_array: Option<VertexArray>,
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
            target: Target::default(),
            swap: std::ptr::null_mut(),
            projection: Projection::default(),
            viewport: gs_rect::default(),
            cull_mode: 0,
            empty_array: None,
        }
    }

    /// The part of `device_leave_context` that every platform has: nothing
    /// that a caller could destroy before the context is entered again stays.
    pub fn leave_context(&mut self) {
        todo!()
    }
}
