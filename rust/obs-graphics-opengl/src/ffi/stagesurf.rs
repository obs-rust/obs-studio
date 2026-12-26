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
        let mut surface = Self {
            gl,
            pack: Buffers::new(gl),
            format,
            width,
            height,
        };
        let size = surface.pitch() as usize * height as usize;
        let created = surface
            .pack
            .reserve(gl::GL_PIXEL_PACK_BUFFER, size, gl::GL_DYNAMIC_READ);
        if !created {
            host::log(LOG_ERROR, "device_stagesurface_create (GL) failed");
            return None;
        }
        Some(surface)
    }

    /// The bytes per row. As in C, whole bytes per pixel, so 0 for DXT1.
    fn pitch(&self) -> u32 {
        let bytes = self.format.bits_per_pixel / 8;
        self.width.wrapping_mul(bytes).wrapping_add(3) & !3
    }

    fn buffer(&self) -> u32 {
        self.pack.get(0).unwrap_or(0)
    }

    /// Lets GL write the texture into the buffer. On failure they can stay
    /// bound.
    fn read(&self, source: &Texture) -> bool {
        let gl = self.gl;
        let (format, ty) = (self.format.gl_format, self.format.gl_type);
        let read = gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, self.buffer())
            && gl.bind_texture(gl::GL_TEXTURE_2D, source.name())
            && gl.read_texture_to_buffer(format, ty);
        if read {
            gl.bind_texture(gl::GL_TEXTURE_2D, 0);
            gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, 0);
        }
        read
    }

    /// [`StageSurface::read`] through a framebuffer. On macOS the transfer is
    /// only asynchronous this way.
    fn read_through_framebuffer(&self, source: &mut Texture) -> bool {
        let gl = self.gl;
        if !gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, self.buffer()) {
            return false;
        }
        let (width, height) = (self.width, self.height);
        let (format, ty) = (self.format.gl_format, self.format.gl_type);
        let read = source.read_through_framebuffer(width, height, |gl, attach| {
            attach() && gl.read_pixels_to_buffer(width, height, format, ty)
        });
        gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, 0);
        // The content is there, also if the last framebuffer cannot be bound.
        read.is_some_and(|(read, _)| read)
    }
}

/// `can_stage`: the reason if the texture does not fit the surface.
fn mismatch(surface: Option<&StageSurface>, source: Option<&Texture>) -> Option<&'static str> {
    let Some(source) = source else {
        return Some("Source texture is NULL");
    };
    let Some(size) = source.flat_size() else {
        return Some("Source texture must be a 2D texture");
    };
    let Some(surface) = surface else {
        return Some("Destination surface is NULL");
    };
    if source.format != surface.format {
        return Some("Source and destination formats do not match");
    }
    (size != (surface.width, surface.height))
        .then_some("Source and destination must have the same dimensions")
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
    // SAFETY: as the caller promises.
    let gl = unsafe { &*device }.gl;
    StageSurface::new(gl, width, height, Format::new(format))
        .map_or(std::ptr::null_mut(), |surface| {
            Box::into_raw(Box::new(surface))
        })
}

/// # Safety
/// See [`stagesurface_create`]. The handle is no longer live after this.
pub unsafe fn stagesurface_destroy(surface: *mut StageSurface) {
    if !surface.is_null() {
        // SAFETY: a live handle from `stagesurface_create`.
        drop(unsafe { Box::from_raw(surface) });
    }
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_size(surface: *const StageSurface) -> (u32, u32) {
    // SAFETY: as the caller promises.
    let surface = unsafe { &*surface };
    (surface.width, surface.height)
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_format(surface: *const StageSurface) -> c_int {
    // SAFETY: as the caller promises.
    unsafe { &*surface }.format.raw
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
    // SAFETY: as the caller promises.
    let (gl, surface, source) = unsafe { ((*device).gl, surface.as_ref(), source.as_mut()) };
    let reason = mismatch(surface, source.as_deref());
    if let Some(reason) = reason {
        host::log(LOG_ERROR, reason);
    }
    let staged = match (reason, surface, source) {
        (None, Some(surface), Some(source)) if through_framebuffer => {
            surface.read_through_framebuffer(source)
        }
        (None, Some(surface), Some(source)) => surface.read(source),
        _ => false,
    };
    if !staged {
        if !through_framebuffer {
            gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, 0);
            gl.bind_texture(gl::GL_TEXTURE_2D, 0);
        }
        host::log(LOG_ERROR, "device_stage_texture (GL) failed");
    }
}

/// The address of the content, and the bytes per row.
///
/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_map(surface: *mut StageSurface) -> Option<(*mut u8, u32)> {
    // SAFETY: as the caller promises.
    let surface = unsafe { &*surface };
    let gl = surface.gl;
    let target = gl::GL_PIXEL_PACK_BUFFER;
    let address = if gl.bind_buffer(target, surface.buffer()) {
        gl.map_buffer(target, gl::GL_READ_ONLY)
    } else {
        None
    };
    let Some(address) = address else {
        host::log(LOG_ERROR, "stagesurf_map (GL) failed");
        return None;
    };
    gl.bind_buffer(target, 0);
    Some((address.cast(), surface.pitch()))
}

/// # Safety
/// See [`stagesurface_create`].
pub unsafe fn stagesurface_unmap(surface: *mut StageSurface) {
    // SAFETY: as the caller promises.
    let surface = unsafe { &*surface };
    let gl = surface.gl;
    if gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, surface.buffer()) {
        gl.unmap_buffer(gl::GL_PIXEL_PACK_BUFFER);
        gl.bind_buffer(gl::GL_PIXEL_PACK_BUFFER, 0);
    }
}
