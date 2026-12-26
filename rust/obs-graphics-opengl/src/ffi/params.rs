//! Shader parameters: `struct gs_shader_param` and the setters of
//! `libobs-opengl/gl-shader.c.h`.
//!
//! A caller holds a pointer to a [`Param`] while a program reads it, so all
//! that changes is behind a cell. No reference to a cell's content leaves this
//! module.

use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char, c_int, c_void};
use std::ptr;

use super::gl::Uniform;
use super::host::{self, LOG_ERROR};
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

    /// How GL takes a value of this type. `None` for a texture, and for a type
    /// without a uniform.
    fn uniform(self) -> Option<Uniform> {
        Some(match self {
            Self::Bool | Self::Int => Uniform::Ints(1),
            Self::Int2 => Uniform::Ints(2),
            Self::Int3 => Uniform::Ints(3),
            Self::Int4 => Uniform::Ints(4),
            Self::Float => Uniform::Floats(1),
            Self::Vec2 => Uniform::Floats(2),
            Self::Vec3 => Uniform::Floats(3),
            Self::Vec4 => Uniform::Floats(4),
            Self::Matrix => Uniform::Matrix,
            Self::Texture | Self::Other(_) => return None,
        })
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

/// Room for a matrix, the largest value that can be uploaded.
const LARGEST_VALUE: usize = 64;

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
    array_count: c_int,
    default: Vec<u8>,
    /// The texture unit, for a texture.
    pub unit: usize,
    pub sampler: Option<usize>,

    pub texture: Cell<*mut Texture>,
    pub srgb: Cell<bool>,
    pub next_sampler: Cell<*mut SamplerState>,
    value: RefCell<Vec<u8>>,
    changed: Cell<bool>,
    version: Cell<u64>,
}

/// Which version of a parameter a program has uploaded.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Uploaded(Option<u64>);

impl Param {
    pub fn new(declared: Declaration, unit: usize) -> Self {
        // Not by the array count, which comes from the shader text and can be
        // anything: an array is never uploaded, as in C.
        let mut value = Vec::with_capacity(declared.default.len().max(LARGEST_VALUE));
        value.extend_from_slice(&declared.default);
        Self {
            ty: declared.ty,
            name: declared.name,
            array_count: declared.array_count,
            default: declared.default,
            unit,
            sampler: declared.sampler,
            texture: Cell::new(ptr::null_mut()),
            srgb: Cell::new(false),
            next_sampler: Cell::new(ptr::null_mut()),
            value: RefCell::new(value),
            changed: Cell::new(declared.ty != ParamType::Texture),
            version: Cell::new(0),
        }
    }

    /// The bytes that [`Param::set_checked`] takes. 0 for a type without a
    /// value.
    fn expected_size(&self) -> usize {
        let one = match (self.ty, self.ty.uniform()) {
            (ParamType::Texture, _) => size_of::<gs_shader_texture>(),
            (_, Some(uniform)) => uniform.size(),
            (_, None) => 0,
        };
        let count = if self.array_count == 0 {
            1
        } else {
            self.array_count
        };
        // A negative count is huge in C, and matches no size either.
        one.wrapping_mul(count as usize)
    }

    /// `shader_param_set_data`. Any size is stored, as in C: a wrong one is
    /// an error only when a draw uploads it, and then nothing is uploaded.
    ///
    /// There is room for every size that can be uploaded, so setting a valid
    /// value never allocates. Only a value that will be refused can be larger.
    pub fn set(&self, data: &[u8]) {
        let mut value = self.value.borrow_mut();
        if value.as_slice() == data {
            return;
        }
        value.clear();
        value.extend_from_slice(data);
        self.changed.set(true);
    }

    /// `gs_shader_set_val`
    ///
    /// # Safety
    /// For a texture, `data` is a `struct gs_shader_texture`.
    pub unsafe fn set_checked(&self, data: &[u8]) {
        let expected = self.expected_size();
        if expected == 0 {
            return;
        }
        if expected != data.len() {
            host::log(
                LOG_ERROR,
                "gs_shader_set_val (GL): Size of shader param does not match the size of the input",
            );
            return;
        }
        if self.ty == ParamType::Texture {
            // An array of textures, which a shader can declare, uses the first
            // one, as in C.
            // SAFETY: at least one, of this type as the caller promises.
            let value = unsafe { data.as_ptr().cast::<gs_shader_texture>().read_unaligned() };
            self.texture.set(value.tex);
            self.srgb.set(value.srgb);
        } else {
            self.set(data);
        }
    }

    /// `gs_shader_set_default`
    pub fn set_default(&self) {
        // A texture has no default: the C reports the wrong size, 0.
        // SAFETY: an empty value is not read as a texture.
        unsafe { self.set_checked(&self.default) };
    }

    /// [`Param::set`] with the bytes of a value.
    ///
    /// # Safety
    /// `value` is live, and has no padding.
    pub unsafe fn set_value<T>(&self, value: *const T) {
        // SAFETY: as the caller promises.
        self.set(unsafe { std::slice::from_raw_parts(value.cast(), size_of::<T>()) });
    }

    /// `gs_shader_set_matrix3`: as a 4x4 matrix.
    ///
    /// # Safety
    /// `value` is a `struct matrix3`: four vectors of four floats.
    pub unsafe fn set_matrix3(&self, value: *const c_void) {
        // SAFETY: as the caller promises.
        let mut matrix = unsafe { value.cast::<[f32; 16]>().read_unaligned() };
        matrix[15] = 1.0;
        // SAFETY: floats.
        unsafe { self.set_value(&raw const matrix) };
    }

    /// The part of `program_set_param_data` for values. The caller handles
    /// textures.
    pub fn upload(&self, location: c_int, uploaded: &mut Uploaded, gl: super::gl::Gl) {
        if self.changed.replace(false) {
            self.version.set(self.version.get().wrapping_add(1));
        }
        let version = Uploaded(Some(self.version.get()));
        if *uploaded == version {
            return;
        }
        // A string or an unknown type is not uploaded, and not reported.
        let Some(uniform) = self.ty.uniform() else {
            return;
        };
        let value = self.value.borrow();
        if value.len() != uniform.size() {
            host::log(
                LOG_ERROR,
                &format!(
                    "Parameter '{}' set to invalid size {}, expected {}",
                    self.name.to_string_lossy(),
                    value.len() as u32,
                    uniform.size()
                ),
            );
            return;
        }
        if gl.set_uniform(location, uniform, &value) {
            *uploaded = version;
        }
    }
}
