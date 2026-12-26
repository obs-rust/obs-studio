//! Shaders and the programs linked from them: `libobs-opengl/gl-shader.c.h`,
//! and the loading of shaders in `gl-subsystem.c.h`.
//!
//! [`ShaderSource`] is what libobs's shader parser and
//! [`crate::shader_parser`] make of a shader's text.

use std::ffi::{CStr, CString, c_char, c_int};

use super::buffers::Attrib;
use super::device::Device;
use super::params::{Declaration, Param};
use super::samplers::{Decode, SamplerState, gs_sampler_info};
use super::textures::Texture;

/// `enum gs_shader_type`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Vertex,
    Pixel,
}

/// An input of a vertex shader.
pub struct Input {
    pub name: CString,
    /// Without its location, which a program has.
    pub attrib: Attrib,
}

pub struct ShaderSource {
    pub glsl: CString,
    pub params: Vec<Declaration>,
    pub inputs: Vec<Input>,
    pub samplers: Vec<gs_sampler_info>,
}

/// `struct gs_shader`. A caller holds pointers to the parameters, so they never
/// move.
pub struct Shader {
    pub stage: Stage,
}

/// `shader_create`. Null, which is logged, if GL does not accept the shader.
/// `messages` gets what the compiler said.
///
/// # Safety
/// For all functions here: a handle is null or live, and not null where the C
/// needs one. No two threads use the device at once, its context is current,
/// and it outlives its shaders.
pub unsafe fn shader_create(
    device: *mut Device,
    stage: Stage,
    source: ShaderSource,
    file: Option<&CStr>,
    messages: &mut Option<CString>,
) -> *mut Shader {
    todo!()
}

/// `gs_shader_destroy`. Unloads the shader if it is loaded, and deletes the
/// programs that have it.
///
/// # Safety
/// See [`shader_create`]. The handle, and those of its parameters, are no
/// longer live after this.
pub unsafe fn shader_destroy(shader: *mut Shader) {
    todo!()
}

/// # Safety
/// See [`shader_create`].
pub unsafe fn load_vertexshader(device: *mut Device, shader: *mut Shader) {
    todo!()
}

/// Unloads all textures. The samplers are the ones of the new shader, or stay
/// if there is none.
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn load_pixelshader(device: *mut Device, shader: *mut Shader) {
    todo!()
}

/// `device_vertexshader_create` and `device_pixelshader_create`: from the text
/// of a shader. Null, which is logged, if it has an error.
///
/// # Safety
/// See [`shader_create`]. `text` is a C string, `file` is null or one, and
/// `error_string` is null or valid to write.
pub unsafe fn shader_from_text(
    device: *mut Device,
    stage: Stage,
    text: *const c_char,
    file: *const c_char,
    error_string: *mut *mut c_char,
) -> *mut Shader {
    todo!()
}

/// `device_load_texture` and `device_load_texture_srgb`
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn load_texture(
    device: *mut Device,
    texture: *mut Texture,
    unit: c_int,
    decode: Decode,
) {
    todo!()
}

/// `device_load_samplerstate`
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn load_samplerstate(device: *mut Device, sampler: *mut SamplerState, unit: c_int) {
    todo!()
}

/// `device_forget_texture`: before the texture is destroyed.
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn forget_texture(device: *mut Device, texture: *mut Texture) {
    todo!()
}

/// # Safety
/// See [`shader_create`].
pub unsafe fn shader_params<'a>(shader: *const Shader) -> &'a [Param] {
    todo!()
}

/// `gs_shader_get_param_by_name`, `gs_shader_get_viewproj_matrix` and
/// `gs_shader_get_world_matrix`
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn param_by_name(shader: *const Shader, name: &CStr) -> *mut Param {
    todo!()
}

/// The programs of a device.
#[derive(Default)]
pub struct Programs;

/// The part of `device_draw` for the program: finds or links the one for the
/// loaded shaders, and gives `load` what it reads from the vertex buffer
/// before GL uses it. False if there is none.
///
/// # Safety
/// See [`shader_create`]. Both shaders are loaded.
pub unsafe fn use_program(device: *mut Device, load: impl FnOnce(&mut Device, &[Attrib])) -> bool {
    todo!()
}

/// `program_update_params`, for the program in use.
///
/// # Safety
/// See [`use_program`], which returned true.
pub unsafe fn update_params(device: *mut Device) {
    todo!()
}
