//! Shader parameters: `struct gs_shader_param` and the setters of
//! `libobs-opengl/gl-shader.c.h`.
//!
//! A caller holds a pointer to a [`Param`] while a program reads it, so all
//! that changes is behind a cell. No reference to a cell's content leaves this
//! module.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_void};

use super::samplers::SamplerState;
use super::textures::Texture;

/// `enum gs_shader_param_type`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    /// The number of a type that has no uniform: unknown, or a string.
    Other(c_int),
    Bool,
    Float,
    Int,
    Vec2,
    Vec3,
    Vec4,
    Int2,
    Int3,
    Int4,
    Matrix,
    Texture,
}

impl ParamType {
    pub fn from_raw(ty: c_int) -> Self {
        match ty {
            1 => Self::Bool,
            2 => Self::Float,
            3 => Self::Int,
            5 => Self::Vec2,
            6 => Self::Vec3,
            7 => Self::Vec4,
            8 => Self::Int2,
            9 => Self::Int3,
            10 => Self::Int4,
            11 => Self::Matrix,
            12 => Self::Texture,
            other => Self::Other(other),
        }
    }

    pub fn raw(self) -> c_int {
        match self {
            Self::Other(ty) => ty,
            Self::Bool => 1,
            Self::Float => 2,
            Self::Int => 3,
            Self::Vec2 => 5,
            Self::Vec3 => 6,
            Self::Vec4 => 7,
            Self::Int2 => 8,
            Self::Int3 => 9,
            Self::Int4 => 10,
            Self::Matrix => 11,
            Self::Texture => 12,
        }
    }
}

/// `struct gs_shader_texture`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct gs_shader_texture {
    pub tex: *mut Texture,
    pub srgb: bool,
}

/// `struct gs_shader_param_info`
#[repr(C)]
pub struct gs_shader_param_info {
    pub ty: c_int,
    pub name: *const c_char,
}

/// What the shader text says about a parameter.
pub struct Declaration {
    pub ty: ParamType,
    pub name: CString,
    pub array_count: c_int,
    pub default: Vec<u8>,
    /// The sampler that reads it, for a texture that has one.
    pub sampler: Option<usize>,
}

/// `struct gs_shader_param`
pub struct Param {
    pub ty: ParamType,
    pub name: CString,
    /// The texture unit, for a texture.
    pub unit: usize,
    pub sampler: Option<usize>,

    pub texture: Cell<*mut Texture>,
    pub srgb: Cell<bool>,
    pub next_sampler: Cell<*mut SamplerState>,
}

/// Which version of a parameter a program has uploaded.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Uploaded(Option<u64>);

impl Param {
    pub fn new(declared: Declaration, unit: usize) -> Self {
        todo!()
    }

    /// `shader_param_set_data`. Any size is stored, as in C: a wrong one is
    /// an error only when a draw uploads it, and then nothing is uploaded.
    ///
    /// There is room for every size that can be uploaded, so setting a valid
    /// value never allocates. Only a value that will be refused can be larger.
    pub fn set(&self, data: &[u8]) {
        todo!()
    }

    /// `gs_shader_set_val`
    ///
    /// # Safety
    /// For a texture, `data` is a `struct gs_shader_texture`.
    pub unsafe fn set_checked(&self, data: &[u8]) {
        todo!()
    }

    /// `gs_shader_set_default`
    pub fn set_default(&self) {
        todo!()
    }

    /// [`Param::set`] with the bytes of a value.
    ///
    /// # Safety
    /// `value` is live, and has no padding.
    pub unsafe fn set_value<T>(&self, value: *const T) {
        todo!()
    }

    /// `gs_shader_set_matrix3`: as a 4x4 matrix.
    ///
    /// # Safety
    /// `value` is a `struct matrix3`: four vectors of four floats.
    pub unsafe fn set_matrix3(&self, value: *const c_void) {
        todo!()
    }

    /// The part of `program_set_param_data` for values. The caller handles
    /// textures.
    pub fn upload(&self, location: c_int, uploaded: &mut Uploaded, gl: super::gl::Gl) {
        todo!()
    }
}
