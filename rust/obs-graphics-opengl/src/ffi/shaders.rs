//! Shaders and the programs linked from them: `libobs-opengl/gl-shader.c.h`,
//! and the loading of shaders in `gl-subsystem.c.h`.
//!
//! [`ShaderSource`] is what libobs's shader parser and
//! [`crate::shader_parser`] make of a shader's text.

use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr;

use super::buffers::Attrib;
use super::device::Device;
use super::gl::{Gl, ProgramName, ShaderName};
use super::host::{self, LOG_DEBUG, LOG_ERROR};
use super::params::{Declaration, Param, ParamType, Uploaded};
use super::parser;
use super::samplers::{
    Decode, SamplerState, gs_sampler_info, samplerstate_create, samplerstate_destroy,
};
use super::textures::Texture;
use super::units::UNITS;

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
    object: ShaderName,
    params: Box<[Param]>,
    inputs: Vec<Input>,
    /// Owned. Null for one that GL could not make.
    samplers: Vec<*mut SamplerState>,
    device: *mut Device,
}

/// The parameters of a shader, or none without one.
///
/// # Safety
/// `shader` is null or live.
unsafe fn params<'a>(shader: *const Shader) -> Option<&'a [Param]> {
    // SAFETY: as the caller promises.
    unsafe { shader.as_ref() }.map(|shader| &*shader.params)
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
    // SAFETY: as the caller promises.
    let gl = unsafe { (*device).gl };
    let Some(object) = ShaderName::compile(gl, stage == Stage::Pixel, &source.glsl, |log| {
        host::log(
            LOG_DEBUG,
            &format!(
                "Compiler warnings/errors for {file}:\n{}",
                log.to_string_lossy(),
                // What the C prints for a null pointer.
                file = file.unwrap_or(c"(null)").to_string_lossy(),
            ),
        );
        *messages = Some(log);
    }) else {
        return ptr::null_mut();
    };

    let mut textures = 0;
    let params = source
        .params
        .into_iter()
        .map(|declared| {
            let unit = textures;
            textures += usize::from(declared.ty == ParamType::Texture);
            Param::new(declared, unit)
        })
        .collect();
    let samplers: Vec<_> = source
        .samplers
        .iter()
        // SAFETY: as the caller promises.
        .map(|info| unsafe { samplerstate_create(device, info) })
        .collect();
    if stage == Stage::Pixel && textures.max(samplers.len()) > UNITS {
        host::log(
            LOG_ERROR,
            &format!(
                "device_pixelshader_create (GL): {file} has {textures} textures and {} samplers, \
                 only the first {UNITS} of each are used",
                samplers.len(),
                file = file.unwrap_or(c"(no file)").to_string_lossy(),
            ),
        );
    }
    let shader = Box::into_raw(Box::new(Shader {
        stage,
        object,
        params,
        inputs: source.inputs,
        samplers,
        device,
    }));
    // SAFETY: as the caller promises.
    unsafe { (*device).shaders.push(shader) };
    shader
}

/// `gs_shader_destroy`. Unloads the shader if it is loaded, and deletes the
/// programs that have it.
///
/// # Safety
/// See [`shader_create`]. The handle, and those of its parameters, are no
/// longer live after this.
pub unsafe fn shader_destroy(shader: *mut Shader) {
    if shader.is_null() {
        return;
    }
    // SAFETY: as the caller promises. No reference to the shader is kept.
    unsafe {
        let device = (*shader).device;
        if ptr::eq((*device).vertex_shader, shader) {
            load_vertexshader(device, ptr::null_mut());
        }
        if ptr::eq((*device).pixel_shader, shader) {
            load_pixelshader(device, ptr::null_mut());
        }
        (*device).programs.remove_shader(shader);
        (*device).shaders.retain(|&other| !ptr::eq(other, shader));
        let shader = Box::from_raw(shader);
        for &sampler in &shader.samplers {
            samplerstate_destroy(sampler);
        }
    }
}

/// # Safety
/// See [`shader_create`].
pub unsafe fn load_vertexshader(device: *mut Device, shader: *mut Shader) {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        if ptr::eq(device.vertex_shader, shader) {
            return;
        }
        if !shader.is_null() && (*shader).stage != Stage::Vertex {
            host::log(LOG_ERROR, "Specified shader is not a vertex shader");
            host::log(LOG_ERROR, "device_load_vertexshader (GL) failed");
            return;
        }
        device.vertex_shader = shader;
    }
}

/// Unloads all textures. The samplers are the ones of the new shader, or stay
/// if there is none.
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn load_pixelshader(device: *mut Device, shader: *mut Shader) {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        if ptr::eq(device.pixel_shader, shader) {
            return;
        }
        if !shader.is_null() && (*shader).stage != Stage::Pixel {
            host::log(LOG_ERROR, "Specified shader is not a pixel shader");
            host::log(LOG_ERROR, "device_load_pixelshader (GL) failed");
            return;
        }
        device.pixel_shader = shader;
        device.units.clear_textures();
        if let Some(shader) = shader.as_ref() {
            device.units.set_samplers(&shader.samplers);
        }
    }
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
    let mut messages = None;
    // SAFETY: as the caller promises.
    let shader = unsafe {
        match parser::parse(stage, CStr::from_ptr(text), file) {
            Some(source) => {
                let file = (!file.is_null()).then(|| CStr::from_ptr(file));
                shader_create(device, stage, source, file, &mut messages)
            }
            None => ptr::null_mut(),
        }
    };
    // SAFETY: as the caller promises.
    unsafe { parser::give_message(messages, error_string) };
    if shader.is_null() {
        let name = match stage {
            Stage::Vertex => "vertex",
            Stage::Pixel => "pixel",
        };
        host::log(
            LOG_ERROR,
            &format!("device_{name}shader_create (GL) failed"),
        );
    }
    shader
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
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        // It needs a pixel shader, for the sampler.
        let (Some(params), Ok(unit)) = (params(device.pixel_shader), usize::try_from(unit)) else {
            host::log(LOG_ERROR, "device_load_texture (GL) failed");
            return;
        };
        device.units.load_texture(params, texture, unit, decode);
    }
}

/// `device_load_samplerstate`
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn load_samplerstate(device: *mut Device, sampler: *mut SamplerState, unit: c_int) {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        // A negative number has no unit either, and is reported.
        let unit = usize::try_from(unit).unwrap_or(UNITS);
        device
            .units
            .load_sampler(params(device.pixel_shader), sampler, unit);
    }
}

/// `device_forget_texture`: before the texture is destroyed.
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn forget_texture(device: *mut Device, texture: *mut Texture) {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        device.units.forget_texture(texture);
        // A shader keeps its textures while another one is loaded, and draws
        // with them when it is loaded again (#7977).
        for param in device.shaders.iter().flat_map(|&it| shader_params(it)) {
            if ptr::eq(param.texture.get(), texture) {
                param.texture.set(ptr::null_mut());
            }
        }
    }
}

/// The part of `gs_samplerstate_destroy` for the device: before the sampler is
/// deleted.
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn forget_sampler(device: *mut Device, sampler: *mut SamplerState) {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        device.units.forget_sampler(sampler, &*sampler);
        // It can be set for a draw that did not come yet (#8037).
        for param in device.shaders.iter().flat_map(|&it| shader_params(it)) {
            if ptr::eq(param.next_sampler.get(), sampler) {
                param.next_sampler.set(ptr::null_mut());
            }
        }
    }
}

/// # Safety
/// See [`shader_create`].
pub unsafe fn shader_params<'a>(shader: *const Shader) -> &'a [Param] {
    // SAFETY: as the caller promises.
    unsafe { params(shader) }.unwrap_or_default()
}

/// `gs_shader_get_param_by_name`, `gs_shader_get_viewproj_matrix` and
/// `gs_shader_get_world_matrix`
///
/// # Safety
/// See [`shader_create`].
pub unsafe fn param_by_name(shader: *const Shader, name: &CStr) -> *mut Param {
    // SAFETY: as the caller promises.
    unsafe { shader_params(shader) }
        .iter()
        .find(|param| param.name.as_c_str() == name)
        .map_or(ptr::null_mut(), |param| ptr::from_ref(param).cast_mut())
}

/// `struct program_param`
struct ProgramParam {
    location: c_int,
    pixel: bool,
    /// Its place in the shader.
    index: usize,
    uploaded: Uploaded,
    /// For a texture: the uniform has the unit, which never changes.
    unit_set: bool,
}

/// `struct gs_program`
struct Program {
    object: ProgramName,
    vertex: *const Shader,
    pixel: *const Shader,
    attribs: Vec<Attrib>,
    params: Vec<ProgramParam>,
}

impl Program {
    /// `gs_program_create`
    ///
    /// # Safety
    /// Live shaders.
    unsafe fn link(gl: Gl, vertex: *const Shader, pixel: *const Shader) -> Option<Self> {
        // SAFETY: as the caller promises.
        let shaders = unsafe { [&*vertex, &*pixel] };
        let object = ProgramName::link(gl, &shaders[0].object, &shaders[1].object, |errors| {
            host::log(
                LOG_DEBUG,
                &format!("Linker warnings/errors:\n{}", errors.to_string_lossy()),
            );
        })?;
        let mut program = Self {
            object,
            vertex,
            pixel,
            attribs: Vec::new(),
            params: Vec::new(),
        };
        let found = program.find_attribs(&shaders[0].inputs) && program.find_params(shaders);
        // The C detaches the shaders in another order after an error.
        program
            .object
            .detach(&shaders[0].object, &shaders[1].object, found);
        found.then_some(program)
    }

    /// `assign_program_attribs`
    fn find_attribs(&mut self, inputs: &[Input]) -> bool {
        inputs.iter().all(|input| {
            let Some(location) = self.object.attrib_location(&input.name) else {
                return false;
            };
            if location == -1 {
                host::log(
                    LOG_ERROR,
                    &format!(
                        "glGetAttribLocation: Could not find attribute '{}'",
                        input.name.to_string_lossy()
                    ),
                );
                return false;
            }
            self.attribs.push(Attrib {
                location,
                ..input.attrib
            });
            true
        })
    }

    /// `assign_program_params`. The compiler drops a parameter that the shader
    /// does not use.
    fn find_params(&mut self, shaders: [&Shader; 2]) -> bool {
        for (pixel, shader) in [false, true].into_iter().zip(shaders) {
            for (index, param) in shader.params.iter().enumerate() {
                let Some(location) = self.object.uniform_location(&param.name) else {
                    return false;
                };
                if location != -1 {
                    self.params.push(ProgramParam {
                        location,
                        pixel,
                        index,
                        uploaded: Uploaded::default(),
                        unit_set: false,
                    });
                }
            }
        }
        true
    }
}

/// The programs of a device, the newest last.
#[derive(Default)]
pub struct Programs {
    all: Vec<Program>,
    /// The one GL uses. `None` is GL's program 0.
    current: Option<usize>,
}

impl Programs {
    fn is(&self, index: usize, vertex: *const Shader, pixel: *const Shader) -> bool {
        let program = &self.all[index];
        ptr::eq(program.vertex, vertex) && ptr::eq(program.pixel, pixel)
    }

    /// `get_shader_program`. Most draws use the program of the draw before.
    ///
    /// # Safety
    /// Live shaders.
    unsafe fn find_or_link(
        &mut self,
        gl: Gl,
        vertex: *const Shader,
        pixel: *const Shader,
    ) -> Option<usize> {
        if let Some(current) = self.current
            && self.is(current, vertex, pixel)
        {
            return Some(current);
        }
        let known = (0..self.all.len()).rfind(|&index| self.is(index, vertex, pixel));
        if known.is_some() {
            return known;
        }
        // SAFETY: as the caller promises.
        self.all.push(unsafe { Program::link(gl, vertex, pixel) }?);
        Some(self.all.len() - 1)
    }

    /// `remove_program_references`, from the newest program.
    fn remove_shader(&mut self, shader: *const Shader) {
        for index in (0..self.all.len()).rev() {
            let program = &self.all[index];
            if !ptr::eq(program.vertex, shader) && !ptr::eq(program.pixel, shader) {
                continue;
            }
            match self.current {
                Some(current) if current == index => {
                    program.object.stop_using();
                    self.current = None;
                }
                Some(current) if current > index => self.current = Some(current - 1),
                _ => {}
            }
            drop(self.all.remove(index));
        }
    }
}

/// The part of `device_draw` for the program: finds or links the one for the
/// loaded shaders, and gives `load` what it reads from the vertex buffer
/// before GL uses it. False if there is none.
///
/// # Safety
/// See [`shader_create`]. Both shaders are loaded.
pub unsafe fn use_program(device: *mut Device, load: impl FnOnce(&mut Device, &[Attrib])) -> bool {
    // SAFETY: as the caller promises.
    unsafe {
        let device = &mut *device;
        let (vertex, pixel) = (device.vertex_shader, device.pixel_shader);
        let Some(index) = device.programs.find_or_link(device.gl, vertex, pixel) else {
            return false;
        };
        // Taken out for the call, so that it can have the device.
        let attribs = std::mem::take(&mut device.programs.all[index].attribs);
        load(device, &attribs);
        let programs = &mut device.programs;
        programs.all[index].attribs = attribs;
        if programs.current != Some(index) {
            if !programs.all[index].object.start_using() {
                return false;
            }
            programs.current = Some(index);
        }
        true
    }
}

/// `program_update_params`, for the program in use.
///
/// # Safety
/// See [`use_program`], which returned true.
pub unsafe fn update_params(device: *mut Device) {
    // SAFETY: as the caller promises. The programs of a shader are deleted
    // with it, so the shaders are live.
    unsafe {
        let Device {
            gl,
            units,
            programs,
            pixel_shader,
            ..
        } = &mut *device;
        let Some(program) = programs.current.map(|index| &mut programs.all[index]) else {
            return;
        };
        let pixel_params = shader_params(*pixel_shader);
        let shaders = [shader_params(program.vertex), shader_params(program.pixel)];
        for known in &mut program.params {
            let param = &shaders[usize::from(known.pixel)][known.index];
            if param.ty != ParamType::Texture {
                param.upload(known.location, &mut known.uploaded, *gl);
                continue;
            }
            let sampler = param.next_sampler.replace(ptr::null_mut());
            if !sampler.is_null()
                && let Some(index) = param.sampler
            {
                units.set_sampler(index, sampler);
            }
            if !known.unit_set {
                known.unit_set = gl.set_uniform_int(known.location, param.unit as c_int);
            }
            // The creation of the shader reported one without a unit.
            if param.unit < UNITS {
                let decode = if param.srgb.get() {
                    Decode::Srgb
                } else {
                    Decode::Skip
                };
                units.load_texture(pixel_params, param.texture.get(), param.unit, decode);
            }
        }
    }
}
