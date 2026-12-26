//! Sampler states: `device_samplerstate_create` and what it calls in
//! `libobs-opengl/gl-subsystem.c.h`. [`super::units`] loads them onto the
//! texture units.

use std::cell::OnceCell;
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

/// If GL converts an sRGB texture to linear values when a shader reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decode {
    Skip,
    Srgb,
}

impl Decode {
    /// `GL_SKIP_DECODE_EXT`, `GL_DECODE_EXT`
    pub fn raw(self) -> c_int {
        match self {
            Self::Skip => 0x8A4A,
            Self::Srgb => 0x8A49,
        }
    }
}

struct Settings {
    min_filter: c_int,
    mag_filter: c_int,
    address: [c_int; 3],
    anisotropy: c_int,
    border_color: u32,
}

/// `struct gs_sampler_state`. The GL objects are deleted in this order.
///
/// The C has a second pair for `GL_TEXTURE_RECTANGLE`, which has no mipmaps.
/// Only macOS makes such textures, and the port does not yet.
pub struct SamplerState {
    skip: SamplerName,
    /// Made when a texture is first read this way.
    srgb: OnceCell<SamplerName>,
    settings: Settings,
    gl: Gl,
    device: *mut Device,
}

/// `convert_filter`: the filters for a smaller and for a larger image.
fn filters(filter: c_int) -> (c_int, c_int) {
    const NEAREST: c_int = 0x2600;
    const LINEAR: c_int = 0x2601;
    const NEAREST_MIPMAP_NEAREST: c_int = 0x2700;
    const LINEAR_MIPMAP_NEAREST: c_int = 0x2701;
    const NEAREST_MIPMAP_LINEAR: c_int = 0x2702;
    const LINEAR_MIPMAP_LINEAR: c_int = 0x2703;
    match filter {
        // GS_FILTER_LINEAR, GS_FILTER_ANISOTROPIC
        1 | 2 => (LINEAR_MIPMAP_LINEAR, LINEAR),
        // GS_FILTER_MIN_MAG_POINT_MIP_LINEAR
        3 => (NEAREST_MIPMAP_LINEAR, NEAREST),
        // GS_FILTER_MIN_POINT_MAG_LINEAR_MIP_POINT
        4 => (NEAREST_MIPMAP_NEAREST, LINEAR),
        // GS_FILTER_MIN_POINT_MAG_MIP_LINEAR
        5 => (NEAREST_MIPMAP_LINEAR, LINEAR),
        // GS_FILTER_MIN_LINEAR_MAG_MIP_POINT
        6 => (LINEAR_MIPMAP_NEAREST, NEAREST),
        // GS_FILTER_MIN_LINEAR_MAG_POINT_MIP_LINEAR
        7 => (LINEAR_MIPMAP_LINEAR, NEAREST),
        // GS_FILTER_MIN_MAG_LINEAR_MIP_POINT
        8 => (LINEAR_MIPMAP_NEAREST, LINEAR),
        // GS_FILTER_POINT
        _ => (NEAREST_MIPMAP_NEAREST, NEAREST),
    }
}

/// `convert_address_mode`
fn address_mode(mode: c_int) -> c_int {
    match mode {
        // GS_ADDRESS_CLAMP: GL_CLAMP_TO_EDGE
        0 => 0x812F,
        // GS_ADDRESS_MIRROR: GL_MIRRORED_REPEAT
        2 => 0x8370,
        // GS_ADDRESS_BORDER
        3 => gl::GL_CLAMP_TO_BORDER,
        // GS_ADDRESS_MIRRORONCE: GL_MIRROR_CLAMP_EXT
        4 => 0x8742,
        // GS_ADDRESS_WRAP: GL_REPEAT
        _ => 0x2901,
    }
}

/// The part of `convert_sampler_info` for the anisotropy: it stays within what
/// the driver can do.
fn anisotropy(gl: Gl, wanted: c_int) -> c_int {
    let most = gl.max_anisotropy().unwrap_or(1);
    let set = if wanted < 1 { 1 } else { wanted.min(most) };
    if set != wanted {
        host::log(
            LOG_DEBUG,
            &format!(
                "convert_sampler_info: 1 <= max_anisotropy <= {most} violated, \
                 selected: {wanted}, set: {set}"
            ),
        );
    }
    set
}

impl Settings {
    /// `convert_sampler_info`
    fn new(gl: Gl, info: &gs_sampler_info) -> Self {
        let (min_filter, mag_filter) = filters(info.filter);
        Self {
            min_filter,
            mag_filter,
            address: [info.address_u, info.address_v, info.address_w].map(address_mode),
            anisotropy: anisotropy(gl, info.max_anisotropy),
            border_color: info.border_color,
        }
    }

    /// `create_gl_sampler`
    fn create(&self, gl: Gl, decode: Decode) -> Option<SamplerName> {
        const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;
        const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
        const GL_TEXTURE_WRAP_S: c_uint = 0x2802;
        const GL_TEXTURE_WRAP_T: c_uint = 0x2803;
        const GL_TEXTURE_WRAP_R: c_uint = 0x8072;
        const GL_TEXTURE_SRGB_DECODE_EXT: c_uint = 0x8A48;

        let address = self.address;
        let name = SamplerName::generate(gl)?;
        for (parameter, value, label) in [
            (GL_TEXTURE_MIN_FILTER, self.min_filter, "MIN_FILTER"),
            (GL_TEXTURE_MAG_FILTER, self.mag_filter, "MAG_FILTER"),
            (GL_TEXTURE_WRAP_S, address[0], "WRAP_S"),
            (GL_TEXTURE_WRAP_T, address[1], "WRAP_T"),
            (GL_TEXTURE_WRAP_R, address[2], "WRAP_R"),
            (GL_TEXTURE_SRGB_DECODE_EXT, decode.raw(), "SRGB_DECODE"),
        ] {
            name.set(parameter, value, label);
        }
        if address.contains(&gl::GL_CLAMP_TO_BORDER) {
            let color = self.border_color.to_ne_bytes();
            name.set_border_color(&color.map(|part| f32::from(part) / 255.0));
        }
        if gl.has_anisotropy() {
            name.set_anisotropy(self.anisotropy);
        }
        Some(name)
    }
}

impl SamplerState {
    fn new(gl: Gl, device: *mut Device, info: &gs_sampler_info) -> Option<Self> {
        let settings = Settings::new(gl, info);
        Some(Self {
            skip: settings.create(gl, Decode::Skip)?,
            srgb: OnceCell::new(),
            settings,
            gl,
            device,
        })
    }

    /// `get_sampler_obj`: the GL object to read a texture this way with, or
    /// `None` if GL could not make it. The next call then tries again.
    pub fn object(&self, decode: Decode) -> Option<c_uint> {
        if decode == Decode::Skip {
            return Some(self.skip.name());
        }
        if self.srgb.get().is_none() {
            // Empty, so this does not fail.
            let _ = self.srgb.set(self.settings.create(self.gl, decode)?);
        }
        self.srgb.get().map(SamplerName::name)
    }

    /// `samplerstate_owns_obj`
    pub fn owns(&self, object: c_uint) -> bool {
        self.skip.name() == object || self.srgb.get().is_some_and(|srgb| srgb.name() == object)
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
    // SAFETY: as the caller promises.
    let (gl, info) = unsafe { ((*device).gl, &*info) };
    SamplerState::new(gl, device, info).map_or(std::ptr::null_mut(), |sampler| {
        Box::into_raw(Box::new(sampler))
    })
}

/// # Safety
/// See [`samplerstate_create`]. The handle is no longer live after this.
pub unsafe fn samplerstate_destroy(sampler: *mut SamplerState) {
    if !sampler.is_null() {
        // SAFETY: a live handle from `samplerstate_create`, whose device is
        // live too.
        let state = unsafe {
            let state = Box::from_raw(sampler);
            (*state.device).units.forget_sampler(sampler, &state);
            state
        };
        drop(state);
    }
}
