//! The texture units: `device_load_texture`, `device_load_samplerstate` and
//! what goes with them in `libobs-opengl/gl-subsystem.c.h`.
//!
//! A unit does not own what it holds. Who destroys a texture or a sampler
//! takes it out of the units first ([`Units::forget_texture`],
//! [`Units::forget_sampler`]), so every pointer here is to a live object.

use std::ffi::c_uint;
use std::ptr;

use super::gl::Gl;
use super::host::{self, LOG_ERROR};
use super::params::{Param, ParamType};
use super::samplers::{Decode, SamplerState};
use super::textures::Texture;

/// `GS_MAX_TEXTURES`
pub const UNITS: usize = 8;

#[derive(Clone, Copy)]
struct Unit {
    texture: *mut Texture,
    /// How the texture was loaded last.
    decode: Decode,
    /// The sampler object that GL has here, or 0.
    bound_sampler: c_uint,
}

pub struct Units {
    gl: Gl,
    units: [Unit; UNITS],
    /// The samplers of the pixel shader, by their order in it.
    samplers: [*mut SamplerState; UNITS],
    /// For a texture that the shader reads without a sampler. Null until the
    /// device made it.
    pub raw_sampler: *mut SamplerState,
}

impl Units {
    pub fn new(gl: Gl) -> Self {
        Self {
            gl,
            units: [Unit {
                texture: ptr::null_mut(),
                decode: Decode::Skip,
                bound_sampler: 0,
            }; UNITS],
            samplers: [ptr::null_mut(); UNITS],
            raw_sampler: ptr::null_mut(),
        }
    }

    /// `clear_textures`
    pub fn clear_textures(&mut self) {
        for (index, unit) in self.units.iter_mut().enumerate() {
            if !unit.texture.is_null() {
                self.gl.active_texture(index);
                // SAFETY: live while it is in a unit.
                let target = unsafe { (*unit.texture).target() };
                self.gl.bind_texture(target, 0);
                unit.texture = ptr::null_mut();
            }
        }
    }

    /// `load_default_pixelshader_samplers`. The samplers past the last unit
    /// stay unbound; the shader reported them when it was made.
    pub fn set_samplers(&mut self, samplers: &[*mut SamplerState]) {
        self.samplers = [ptr::null_mut(); UNITS];
        for (unit, &sampler) in self.samplers.iter_mut().zip(samplers) {
            *unit = sampler;
        }
    }

    /// Replaces the sampler at `index` for the textures loaded from now on. An
    /// index without a unit is ignored.
    pub fn set_sampler(&mut self, index: usize, sampler: *mut SamplerState) {
        if let Some(unit) = self.samplers.get_mut(index) {
            *unit = sampler;
        }
    }

    /// `device_bind_sampler_unit`
    fn bind_sampler(&mut self, index: usize, object: c_uint) -> bool {
        let unit = &mut self.units[index];
        if unit.bound_sampler == object {
            return true;
        }
        if !self.gl.bind_sampler(index, object) {
            return false;
        }
        unit.bound_sampler = object;
        true
    }

    /// Binds the sampler that a texture is read with, and returns whether GL
    /// did it. With no sampler, the texture's own parameters apply.
    fn apply_sampler(
        &mut self,
        index: usize,
        sampler: *mut SamplerState,
        texture: &Texture,
        decode: Decode,
        texture_bound: bool,
    ) -> bool {
        // SAFETY: a sampler in the units, or the raw one, is live.
        let object = match unsafe { sampler.as_ref() } {
            Some(sampler) => match sampler.object(decode) {
                Some(object) => object,
                None => return false,
            },
            None => 0,
        };
        if !self.bind_sampler(index, object) {
            return false;
        }
        if object != 0 || texture.decode() == Some(decode) {
            return true;
        }
        let bound = texture_bound
            || (self.gl.active_texture(index)
                && self.gl.bind_texture(texture.target(), texture.name()));
        bound && texture.set_decode(decode)
    }

    /// `device_load_texture_internal`, once there is a pixel shader. `params`
    /// are the ones of that shader.
    ///
    /// # Safety
    /// `texture` is null or live.
    pub unsafe fn load_texture(
        &mut self,
        params: &[Param],
        texture: *mut Texture,
        index: usize,
        decode: Decode,
    ) {
        // SAFETY: as the caller promises.
        if !unsafe { self.try_load_texture(params, texture, index, decode) } {
            host::log(LOG_ERROR, "device_load_texture (GL) failed");
        }
    }

    /// # Safety
    /// See [`Units::load_texture`].
    unsafe fn try_load_texture(
        &mut self,
        params: &[Param],
        pointer: *mut Texture,
        index: usize,
        decode: Decode,
    ) -> bool {
        let Some(unit) = self.units.get_mut(index) else {
            return false;
        };
        let last = unit.texture;
        unit.decode = decode;
        let same = ptr::eq(last, pointer);
        // SAFETY: as the caller promises.
        let texture = unsafe { pointer.as_ref() };
        let param = params
            .iter()
            .find(|param| param.ty == ParamType::Texture && param.unit == index);

        if !same {
            if !self.gl.active_texture(index) {
                return false;
            }
            // SAFETY: live while it is in a unit.
            if let Some(last) = unsafe { last.as_ref() }
                && texture.is_none_or(|texture| texture.target() != last.target())
            {
                self.gl.bind_texture(last.target(), 0);
            }
            self.units[index].texture = pointer;
            if let Some(param) = param {
                param.texture.set(pointer);
            }
        }
        let (Some(param), Some(texture)) = (param, texture) else {
            return true;
        };
        param.texture.set(pointer);
        let sampler = match param.sampler {
            None => self.raw_sampler,
            Some(sampler) => self
                .samplers
                .get(sampler)
                .copied()
                .unwrap_or(ptr::null_mut()),
        };
        if !same
            && !(self.gl.bind_texture(texture.target(), texture.name()) && texture.apply_swizzle())
        {
            return false;
        }
        self.apply_sampler(index, sampler, texture, decode, !same)
    }

    /// `device_load_samplerstate`. `params` are the ones of the pixel shader,
    /// or `None` without one, which unloads the sampler.
    ///
    /// # Safety
    /// `sampler` is null or live.
    pub unsafe fn load_sampler(
        &mut self,
        params: Option<&[Param]>,
        sampler: *mut SamplerState,
        index: usize,
    ) {
        const FAILED: &str = "device_load_samplerstate (GL) failed";
        let Some(loaded) = self.samplers.get_mut(index) else {
            host::log(LOG_ERROR, FAILED);
            return;
        };
        let sampler = if params.is_some() {
            sampler
        } else {
            ptr::null_mut()
        };
        if ptr::eq(*loaded, sampler) {
            return;
        }
        *loaded = sampler;
        for param in params.unwrap_or_default() {
            if param.ty != ParamType::Texture || param.sampler != Some(index) {
                continue;
            }
            let Some(unit) = self.units.get(param.unit).copied() else {
                continue;
            };
            if unit.texture.is_null() {
                continue;
            }
            // SAFETY: as the caller promises.
            let object = match unsafe { sampler.as_ref() } {
                Some(sampler) => sampler.object(unit.decode),
                None => Some(0),
            };
            if !object.is_some_and(|object| self.bind_sampler(param.unit, object)) {
                host::log(LOG_ERROR, FAILED);
                return;
            }
        }
    }

    /// `device_forget_texture`. GL itself unbinds a texture that is deleted.
    /// `params` are the ones of the pixel shader.
    pub fn forget_texture(&mut self, params: &[Param], texture: *mut Texture) {
        for unit in &mut self.units {
            if ptr::eq(unit.texture, texture) {
                unit.texture = ptr::null_mut();
            }
        }
        for param in params {
            if ptr::eq(param.texture.get(), texture) {
                param.texture.set(ptr::null_mut());
            }
        }
    }

    /// The part of `gs_samplerstate_destroy` for the units.
    pub fn forget_sampler(&mut self, pointer: *mut SamplerState, sampler: &SamplerState) {
        for index in 0..UNITS {
            if ptr::eq(self.samplers[index], pointer) {
                self.samplers[index] = ptr::null_mut();
            }
            let bound = self.units[index].bound_sampler;
            if bound != 0 && sampler.owns(bound) {
                self.gl.bind_sampler(index, 0);
                self.units[index].bound_sampler = 0;
            }
        }
    }
}
