//! 2D, volume and cube textures: `libobs-opengl/gl-texture2d.c.h`,
//! `gl-texture3d.c.h` and `gl-texturecube.c.h`, and the texture copies of
//! `gl-helpers.c.h` and `gl-subsystem.c.h`. Loading a texture onto a unit
//! comes with the shaders.

use std::ffi::{c_int, c_uint, c_void};
use std::ptr;

use super::device::{CopyMethod, Device};
use super::formats::{Format, total_levels};
use super::gl::{self, Buffers, Framebuffer, Gl, Image, TextureName};
use super::host::{self, LOG_ERROR};

/// `GS_DYNAMIC` and `GS_GL_DUMMYTEX` of `libobs/graphics/graphics.h`.
const GS_DYNAMIC: u32 = 1 << 1;
const GS_GL_DUMMYTEX: u32 = 1 << 3;

#[derive(Clone, Copy)]
pub enum Shape {
    Flat { width: u32, height: u32 },
    Volume { width: u32, height: u32, depth: u32 },
    Cube { size: u32 },
}

impl Shape {
    fn target(self) -> c_uint {
        todo!()
    }

    fn size(self) -> [u32; 3] {
        todo!()
    }
}

/// `struct fbo_info`
struct SizedFramebuffer {
    framebuffer: Framebuffer,
    width: u32,
    height: u32,
}

/// `struct gs_texture` and the structs that start with it. The fields are
/// dropped, and their GL objects deleted, in the order of the C.
pub struct Texture {
    /// What a caller writes a dynamic texture through.
    unpack: Buffers,
    name: TextureName,
    framebuffer: Option<SizedFramebuffer>,
    gl: Gl,
    pub format: Format,
    pub shape: Shape,
    dynamic: bool,
}

/// The images that a caller gives for a new texture: each face, and in it
/// each level, from the largest.
struct Images(*const *const u8);

impl Images {
    /// Null, for undefined content, if there are none.
    ///
    /// # Safety
    /// The array has one more entry.
    unsafe fn next(&mut self) -> *const c_void {
        todo!()
    }
}

impl Texture {
    /// `None`, with everything deleted again, if GL reports an error.
    ///
    /// # Safety
    /// `data` is null, or has an image for every face and level, of the size
    /// that the format gives it, or null.
    unsafe fn new(
        gl: Gl,
        shape: Shape,
        format: Format,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> Option<Self> {
        todo!()
    }

    /// `create_pixel_unpack_buffer`, with room for the first level.
    fn create_unpack_buffer(&mut self) -> bool {
        todo!()
    }

    /// Without content. A volume gets its first level, as in C.
    fn init_dummy(&self) -> bool {
        todo!()
    }

    /// `upload_texture_2d`, `upload_texture_3d` and `upload_texture_cube`.
    /// 0 levels means all.
    ///
    /// # Safety
    /// See [`Texture::new`].
    unsafe fn upload(&self, levels: u32, mut images: Images) -> bool {
        todo!()
    }

    /// `gl_init_face` and `gl_init_volume`.
    ///
    /// # Safety
    /// `images` has as many more.
    unsafe fn define_levels(&self, target: c_uint, levels: u32, images: &mut Images) -> bool {
        todo!()
    }

    /// `get_fbo`: the framebuffer to read this texture through, made for the
    /// size. The C keeps the one for the last size only, but does not delete
    /// the one before; this does.
    fn framebuffer(&mut self, width: u32, height: u32) -> Option<&Framebuffer> {
        todo!()
    }

    /// Makes this texture the source of the reads that `read` does. Returns its
    /// result, and whether the last framebuffer is bound again; `None` if it
    /// was not called.
    pub fn read_through_framebuffer(
        &mut self,
        width: u32,
        height: u32,
        read: impl FnOnce(Gl, &mut dyn FnMut() -> bool) -> bool,
    ) -> Option<(bool, bool)> {
        todo!()
    }

    pub fn flat_size(&self) -> Option<(u32, u32)> {
        todo!()
    }

    /// `is_texture_2d`: [`Texture::flat_size`], and logs if it is `None`.
    fn expect_flat(&self, function: &str) -> Option<(u32, u32)> {
        todo!()
    }

    pub fn name(&self) -> c_uint {
        todo!()
    }

    fn unpack_buffer(&self) -> c_uint {
        todo!()
    }

    /// The address to write the content to, and the bytes per row.
    fn map(&self) -> Option<(*mut u8, u32)> {
        todo!()
    }

    fn unmap(&self) {
        todo!()
    }

    /// Fills the bound texture from the bound buffer.
    fn replace_from_buffer(&self, width: u32, height: u32) -> bool {
        todo!()
    }
}

/// `gl_copy_fbo`
fn copy_through_framebuffer(
    destination: (c_uint, c_uint),
    to: (u32, u32),
    source: &mut Texture,
    from: (u32, u32),
    size: (u32, u32),
) -> bool {
    todo!()
}

/// The part of the source to copy, and where it goes.
#[derive(Clone, Copy)]
pub struct Region {
    pub to: (u32, u32),
    pub from: (u32, u32),
    /// 0 for the rest of the source.
    pub size: (u32, u32),
}

/// `device_copy_texture_region`; the reason if it cannot be done. `None` is
/// an error of GL, which is logged already.
///
/// # Safety
/// The textures are null or live, and may be the same.
unsafe fn copy(
    device: &Device,
    destination: *mut Texture,
    source: *mut Texture,
    region: Region,
) -> Result<(), Option<&'static str>> {
    todo!()
}

/// Null if GL reports an error.
///
/// # Safety
/// For all functions here: a handle is null or live, and not null where the C
/// needs one. No two threads use the device at once, its context is current,
/// and it outlives its textures. See [`Texture::new`] for `data`.
pub unsafe fn texture_create(
    device: *mut Device,
    shape: Shape,
    format: c_int,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut Texture {
    todo!()
}

/// # Safety
/// See [`texture_create`]. The handle is no longer live after this.
pub unsafe fn texture_destroy(texture: *mut Texture) {
    todo!()
}

/// The width and height of a 2D texture; for another it logs, and is 0.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_size(texture: *const Texture, function: &str) -> (u32, u32) {
    todo!()
}

/// `gs_cubetexture_get_size`
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn cubetexture_size(texture: *const Texture) -> u32 {
    todo!()
}

/// The `enum gs_color_format`.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_format(texture: *const Texture) -> c_int {
    todo!()
}

/// The `enum gs_texture_type`.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_type(texture: *const Texture) -> c_int {
    todo!()
}

/// `gs_texture_is_rect`. No texture made here is one.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_is_rect(texture: *const Texture) -> bool {
    todo!()
}

/// `gs_texture_get_obj`: the address of the GL name.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_object(texture: *const Texture) -> *mut c_void {
    todo!()
}

/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_map(texture: *mut Texture) -> Option<(*mut u8, u32)> {
    todo!()
}

/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_unmap(texture: *mut Texture) {
    todo!()
}

/// # Safety
/// See [`texture_create`]. The textures may be the same.
pub unsafe fn copy_texture(
    device: *mut Device,
    destination: *mut Texture,
    source: *mut Texture,
    region: Region,
) {
    todo!()
}
