//! Staging surfaces, which copy a texture back from the GPU:
//! `libobs-opengl/gl-stagesurf.c.h`.

use std::ffi::c_int;

use super::device::Device;
use super::formats::Format;
use super::gl::{self, Buffers, Gl};
use super::host::{self, LOG_ERROR};
use super::textures::Texture;

/// `struct gs_stage_surface`
pub struct StageSurface {
    gl: Gl,
    pack: Buffers,
    pub format: Format,
    pub width: u32,
    pub height: u32,
}

impl StageSurface {
    fn new(gl: Gl, width: u32, height: u32, format: Format) -> Option<Self> {
        todo!()
    }

    /// The bytes per row. As in C, whole bytes per pixel, so 0 for DXT1.
    fn pitch(&self) -> u32 {
        todo!()
    }

    fn buffer(&self) -> u32 {
        todo!()
    }

    /// Lets GL write the texture into the buffer. On failure they can stay
    /// bound.
    fn read(&self, source: &Texture) -> bool {
        todo!()
    }

    /// [`StageSurface::read`] through a framebuffer. On macOS the transfer is
    /// only asynchronous this way.
    fn read_through_framebuffer(&self, source: &mut Texture) -> bool {
        todo!()
    }
}

/// `can_stage`: the reason if the texture does not fit the surface.
fn mismatch(surface: Option<&StageSurface>, source: Option<&Texture>) -> Option<&'static str> {
    todo!()
}

/// Null if GL reports an error.
///
/// # Safety
/// For all functions here: a handle is null or live, and not null where the C
/// needs one. No two threads use the device at once, its context is current,
/// and it outlives its surfaces.
pub unsafe fn stagesurface_create(
    device: *mut Device,
    width: u32,
    height: u32,
    format: c_int,
) -> *mut StageSurface {
    todo!()
}

/// # Safety
/// See [`stagesurface_create`]. The handle is no longer live after this.
pub unsafe fn stagesurface_destroy(surface: *mut StageSurface) {
    todo!()
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_size(surface: *const StageSurface) -> (u32, u32) {
    todo!()
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_format(surface: *const StageSurface) -> c_int {
    todo!()
}

/// `device_stage_texture`. `through_framebuffer` is the variant for macOS.
///
/// # Safety
/// See [`stagesurface_create`]. The texture is null or live.
pub unsafe fn stage_texture(
    device: *mut Device,
    surface: *mut StageSurface,
    source: *mut Texture,
    through_framebuffer: bool,
) {
    todo!()
}

/// The address of the content, and the bytes per row.
///
/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_map(surface: *mut StageSurface) -> Option<(*mut u8, u32)> {
    todo!()
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_unmap(surface: *mut StageSurface) {
    todo!()
}
