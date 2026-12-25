//! 2D, volume and cube textures: `libobs-opengl/gl-texture2d.c.h`,
//! `gl-texture3d.c.h` and `gl-texturecube.c.h`, and the texture copies of
//! `gl-helpers.c.h` and `gl-subsystem.c.h`. Loading a texture onto a unit
//! comes with the shaders.

use std::cell::Cell;
use std::ffi::{c_int, c_uint, c_void};
use std::ptr;

use super::device::{CopyMethod, Device};
use super::formats::{Format, total_levels};
use super::gl::{self, Buffers, Framebuffer, Gl, Image, TextureName};
use super::host::{self, LOG_ERROR};
use super::samplers::Decode;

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
        match self {
            Self::Flat { .. } => gl::GL_TEXTURE_2D,
            Self::Volume { .. } => gl::GL_TEXTURE_3D,
            Self::Cube { .. } => gl::GL_TEXTURE_CUBE_MAP,
        }
    }

    fn size(self) -> [u32; 3] {
        match self {
            Self::Flat { width, height } => [width, height, 1],
            Self::Volume {
                width,
                height,
                depth,
            } => [width, height, depth],
            Self::Cube { size } => [size, size, 1],
        }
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
    /// The parameters that [`super::units`] sets when the texture is bound.
    swizzled: Cell<bool>,
    decode: Cell<Option<Decode>>,
    device: *mut Device,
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
        if self.0.is_null() {
            return ptr::null();
        }
        // SAFETY: as the caller promises.
        unsafe {
            let image = *self.0;
            self.0 = self.0.add(1);
            image.cast()
        }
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
        device: *mut Device,
        shape: Shape,
        format: Format,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> Option<Self> {
        let flat_or_volume = !matches!(shape, Shape::Cube { .. });
        let mut texture = Self {
            unpack: Buffers::new(gl),
            name: TextureName::new(gl),
            framebuffer: None,
            gl,
            format,
            shape,
            dynamic: flat_or_volume && flags & GS_DYNAMIC != 0,
            swizzled: Cell::new(false),
            decode: Cell::new(None),
            device,
        };
        if !texture.name.generate() {
            return None;
        }
        let created = if flat_or_volume && flags & GS_GL_DUMMYTEX != 0 {
            texture.init_dummy()
        } else {
            (!texture.dynamic || texture.create_unpack_buffer())
                // SAFETY: as the caller promises.
                && unsafe { texture.upload(levels, Images(data)) }
        };
        created.then_some(texture)
    }

    /// `create_pixel_unpack_buffer`, with room for the first level.
    fn create_unpack_buffer(&mut self) -> bool {
        let [width, height, depth] = self.shape.size();
        let size = if self.format.compressed() {
            u64::from(self.format.compressed_size(width, height)) * u64::from(depth)
        } else {
            u64::from(self.format.pitch(width)) * u64::from(height) * u64::from(depth)
        };
        self.unpack.reserve(
            gl::GL_PIXEL_UNPACK_BUFFER,
            size as usize,
            gl::GL_DYNAMIC_DRAW,
        )
    }

    /// Without content. A volume gets its first level, as in C.
    fn init_dummy(&self) -> bool {
        let target = self.shape.target();
        if !self.gl.bind_texture(target, self.name.get()) {
            return false;
        }
        if matches!(self.shape, Shape::Volume { .. }) {
            // SAFETY: no images. The C does not look at the result either.
            unsafe { self.define_levels(target, 1, &mut Images(ptr::null())) };
        }
        let limited = self.gl.set_texture_max_level(target, 0);
        let unbound = self.gl.bind_texture(target, 0);
        limited && unbound
    }

    /// `upload_texture_2d`, `upload_texture_3d` and `upload_texture_cube`.
    /// 0 levels means all.
    ///
    /// # Safety
    /// See [`Texture::new`].
    unsafe fn upload(&self, levels: u32, mut images: Images) -> bool {
        let [width, height, depth] = self.shape.size();
        let levels = if levels == 0 {
            total_levels(width, height, depth)
        } else {
            levels
        };
        let target = self.shape.target();
        if !self.gl.bind_texture(target, self.name.get()) {
            return false;
        }
        let mut success = true;
        let faces = match self.shape {
            // From GL_TEXTURE_CUBE_MAP_POSITIVE_X on
            Shape::Cube { .. } => 0x8515..0x8515 + 6,
            Shape::Flat { .. } | Shape::Volume { .. } => target..target + 1,
        };
        for face in faces {
            // SAFETY: as the caller promises.
            success &= unsafe { self.define_levels(face, levels, &mut images) };
        }
        success &= self
            .gl
            .set_texture_max_level(target, levels.wrapping_sub(1) as c_int);
        success &= self.gl.bind_texture(target, 0);
        success
    }

    /// `gl_init_face` and `gl_init_volume`.
    ///
    /// # Safety
    /// `images` has as many more.
    unsafe fn define_levels(&self, target: c_uint, levels: u32, images: &mut Images) -> bool {
        let mut success = true;
        let mut size = self.shape.size();
        let volume = matches!(self.shape, Shape::Volume { .. });
        for level in 0..levels {
            let [width, height, depth] = size;
            let image = Image {
                target,
                level: level as c_int,
                internal_format: self.format.gl_internal_format,
                format: self.format.gl_format,
                ty: self.format.gl_type,
                width: width as c_int,
                height: height as c_int,
                depth: volume.then_some(depth as c_int),
                compressed_size: self.format.compressed().then(|| {
                    self.format
                        .compressed_size(width, height)
                        .wrapping_mul(depth) as c_int
                }),
            };
            // SAFETY: as the caller promises.
            success &= unsafe { self.gl.define_image(&image, images.next()) };
            size = size.map(|side| if side > 1 { side / 2 } else { side });
        }
        success
    }

    /// `get_fbo`: the framebuffer to read this texture through, made for the
    /// size. The C keeps the one for the last size only, but does not delete
    /// the one before; this does.
    fn framebuffer(&mut self, width: u32, height: u32) -> Option<&Framebuffer> {
        let fits = |sized: &SizedFramebuffer| (sized.width, sized.height) == (width, height);
        if !self.framebuffer.as_ref().is_some_and(fits) {
            self.framebuffer = Some(SizedFramebuffer {
                framebuffer: Framebuffer::generate(self.gl)?,
                width,
                height,
            });
        }
        self.framebuffer.as_ref().map(|sized| &sized.framebuffer)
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
        let gl = self.gl;
        let (target, name) = (self.shape.target(), self.name.get());
        let framebuffer = self.framebuffer(width, height)?.name();
        let last = gl.read_framebuffer_binding()?;
        if !gl.bind_read_framebuffer(framebuffer) {
            return None;
        }
        let success = read(gl, &mut || gl.attach_to_read_framebuffer(target, name));
        let restored = gl.bind_read_framebuffer(last);
        Some((success, restored))
    }

    pub fn flat_size(&self) -> Option<(u32, u32)> {
        match self.shape {
            Shape::Flat { width, height } => Some((width, height)),
            Shape::Volume { .. } | Shape::Cube { .. } => None,
        }
    }

    /// `is_texture_2d`: [`Texture::flat_size`], and logs if it is `None`.
    fn expect_flat(&self, function: &str) -> Option<(u32, u32)> {
        let size = self.flat_size();
        if size.is_none() {
            host::log(
                LOG_ERROR,
                &format!("{function} (GL) failed:  Not a 2D texture"),
            );
        }
        size
    }

    pub fn name(&self) -> c_uint {
        self.name.get()
    }

    pub fn target(&self) -> c_uint {
        self.shape.target()
    }

    /// `apply_swizzle`, once: a shader reads the one channel of `GS_A8` as
    /// alpha, with white. The texture is bound.
    pub fn apply_swizzle(&self) -> bool {
        const GL_TEXTURE_SWIZZLE_R: c_uint = 0x8E42;
        const GL_ONE: c_int = 1;
        const GL_RED: c_int = 0x1903;
        if !self.format.alpha_only() || self.swizzled.get() {
            return true;
        }
        let mut success = true;
        for (parameter, value) in (GL_TEXTURE_SWIZZLE_R..).zip([GL_ONE, GL_ONE, GL_ONE, GL_RED]) {
            success &= self
                .gl
                .set_texture_parameter(self.target(), parameter, value);
        }
        self.swizzled.set(success);
        success
    }

    /// What [`Texture::set_decode`] set last.
    pub fn decode(&self) -> Option<Decode> {
        self.decode.get()
    }

    /// For reading the texture without a sampler. It is bound.
    pub fn set_decode(&self, decode: Decode) -> bool {
        const GL_TEXTURE_SRGB_DECODE_EXT: c_uint = 0x8A48;
        let success =
            self.gl
                .set_texture_parameter(self.target(), GL_TEXTURE_SRGB_DECODE_EXT, decode.raw());
        if success {
            self.decode.set(Some(decode));
        }
        success
    }

    fn unpack_buffer(&self) -> c_uint {
        self.unpack.get(0).unwrap_or(0)
    }

    /// The address to write the content to, and the bytes per row.
    fn map(&self) -> Option<(*mut u8, u32)> {
        let (width, height) = self.expect_flat("gs_texture_map")?;
        if !self.dynamic {
            host::log(LOG_ERROR, "Texture is not dynamic");
            return None;
        }
        let gl = self.gl;
        let target = gl::GL_PIXEL_UNPACK_BUFFER;
        if !gl.bind_buffer(target, self.unpack_buffer()) {
            return None;
        }
        let (pitch, address) = if self.format.compressed() {
            let pitch = self.format.compressed_pitch(width);
            (pitch, gl.map_buffer(target, gl::GL_WRITE_ONLY))
        } else {
            // The upload replaces the whole image.
            let pitch = self.format.pitch(width);
            let size = pitch as usize * height as usize;
            (pitch, gl.map_buffer_to_replace(target, size))
        };
        gl.bind_buffer(target, 0);
        address.map(|address| (address.cast(), pitch))
    }

    fn unmap(&self) {
        let gl = self.gl;
        let success = self
            .expect_flat("gs_texture_unmap")
            .is_some_and(|(width, height)| {
                gl.bind_buffer(gl::GL_PIXEL_UNPACK_BUFFER, self.unpack_buffer())
                    && gl.unmap_buffer(gl::GL_PIXEL_UNPACK_BUFFER)
                    && gl.bind_texture(gl::GL_TEXTURE_2D, self.name.get())
                    && self.replace_from_buffer(width, height)
            });
        gl.bind_buffer(gl::GL_PIXEL_UNPACK_BUFFER, 0);
        gl.bind_texture(gl::GL_TEXTURE_2D, 0);
        if !success {
            host::log(LOG_ERROR, "gs_texture_unmap (GL) failed");
        }
    }

    /// Fills the bound texture from the bound buffer.
    fn replace_from_buffer(&self, width: u32, height: u32) -> bool {
        self.gl.replace_image_from_buffer(&Image {
            target: gl::GL_TEXTURE_2D,
            level: 0,
            internal_format: self.format.gl_internal_format,
            format: self.format.gl_format,
            ty: self.format.gl_type,
            width: width as c_int,
            height: height as c_int,
            depth: None,
            compressed_size: self
                .format
                .compressed()
                .then(|| self.format.compressed_size(width, height) as c_int),
        })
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
    let (target, name) = destination;
    source
        .read_through_framebuffer(size.0, size.1, |gl, attach| {
            let copied = gl.bind_texture(target, name)
                && attach()
                && gl.read_first_attachment()
                && gl.copy_to_texture(target, to, from, size);
            let unbound = gl.bind_texture(target, 0);
            copied && unbound
        })
        .is_some_and(|(copied, restored)| copied && restored)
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
    if source.is_null() {
        return Err(Some("Source texture is NULL"));
    }
    if destination.is_null() {
        return Err(Some("Destination texture is NULL"));
    }
    // SAFETY: live. The borrow ends before the one of the source starts.
    let (to_format, to_size, to) = unsafe {
        let texture = &*destination;
        let object = (texture.shape.target(), texture.name());
        (texture.format, texture.flat_size(), object)
    };
    // SAFETY: live, and no other borrow is.
    let source = unsafe { &mut *source };
    let (Some(to_size), Some(from_size)) = (to_size, source.flat_size()) else {
        return Err(Some("Source and destination textures must be 2D textures"));
    };
    if to_format.general() != source.format.general() {
        return Err(Some("Source and destination formats do not match"));
    }
    let rest = |wanted: u32, side: u32, start: u32| {
        if wanted == 0 {
            side.wrapping_sub(start)
        } else {
            wanted
        }
    };
    let size = (
        rest(region.size.0, from_size.0, region.from.0),
        rest(region.size.1, from_size.1, region.from.1),
    );
    if to_size.0.wrapping_sub(region.to.0) < size.0 || to_size.1.wrapping_sub(region.to.1) < size.1
    {
        return Err(Some(
            "Destination texture region is not big enough to hold the source region",
        ));
    }
    let from = (source.shape.target(), source.name());
    let gl = device.gl;
    let copied = match device.copy_method {
        CopyMethod::Arb => gl.copy_image(from, region.from, to, region.to, size),
        CopyMethod::Nv => gl.copy_image_nv(from, region.from, to, region.to, size),
        CopyMethod::Framebuffer => {
            let copied = copy_through_framebuffer(to, region.to, source, region.from, size);
            if !copied {
                host::log(LOG_ERROR, "gl_copy_texture failed");
            }
            copied
        }
    };
    if copied { Ok(()) } else { Err(None) }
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
    // SAFETY: as the caller promises.
    let texture = unsafe {
        Texture::new(
            (*device).gl,
            device,
            shape,
            Format::new(format),
            levels,
            data,
            flags,
        )
    };
    let Some(texture) = texture else {
        let function = match shape {
            Shape::Flat { .. } => "device_texture_create",
            Shape::Volume { .. } => "device_voltexture_create",
            Shape::Cube { .. } => "device_cubetexture_create",
        };
        host::log(LOG_ERROR, &format!("{function} (GL) failed"));
        return ptr::null_mut();
    };
    Box::into_raw(Box::new(texture))
}

/// # Safety
/// See [`texture_create`]. The handle is no longer live after this.
pub unsafe fn texture_destroy(texture: *mut Texture) {
    if !texture.is_null() {
        // SAFETY: a live handle from `texture_create`, whose device is live
        // too.
        unsafe {
            super::shaders::forget_texture((*texture).device, texture);
            drop(Box::from_raw(texture));
        }
    }
}

/// The width and height of a 2D texture; for another it logs, and is 0.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_size(texture: *const Texture, function: &str) -> (u32, u32) {
    // SAFETY: as the caller promises.
    unsafe { &*texture }.expect_flat(function).unwrap_or((0, 0))
}

/// `gs_cubetexture_get_size`
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn cubetexture_size(texture: *const Texture) -> u32 {
    // SAFETY: as the caller promises.
    if let Shape::Cube { size } = unsafe { &*texture }.shape {
        return size;
    }
    host::log(
        LOG_ERROR,
        "gs_cubetexture_get_size (GL) failed:  Not a cubemap texture",
    );
    0
}

/// The `enum gs_color_format`.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_format(texture: *const Texture) -> c_int {
    // SAFETY: as the caller promises.
    unsafe { &*texture }.format.raw
}

/// The `enum gs_texture_type`.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_type(texture: *const Texture) -> c_int {
    // SAFETY: as the caller promises.
    match unsafe { &*texture }.shape {
        Shape::Flat { .. } => 0,
        Shape::Volume { .. } => 1,
        Shape::Cube { .. } => 2,
    }
}

/// `gs_texture_is_rect`. No texture made here is one.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_is_rect(texture: *const Texture) -> bool {
    // SAFETY: as the caller promises.
    let texture = unsafe { &*texture };
    if !matches!(texture.shape, Shape::Volume { .. })
        && texture.expect_flat("gs_texture_is_rect").is_none()
    {
        host::log(LOG_ERROR, "gs_texture_is_rect (GL) failed");
    }
    false
}

/// `gs_texture_get_obj`: the address of the GL name.
///
/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_object(texture: *const Texture) -> *mut c_void {
    // SAFETY: as the caller promises.
    let texture = unsafe { &*texture };
    if texture.expect_flat("gs_texture_get_obj").is_none() {
        host::log(LOG_ERROR, "gs_texture_get_obj (GL) failed");
        return ptr::null_mut();
    }
    texture.name.address().cast_mut().cast()
}

/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_map(texture: *mut Texture) -> Option<(*mut u8, u32)> {
    // SAFETY: as the caller promises.
    let mapped = unsafe { &*texture }.map();
    if mapped.is_none() {
        host::log(LOG_ERROR, "gs_texture_map (GL) failed");
    }
    mapped
}

/// # Safety
/// See [`texture_create`].
pub unsafe fn texture_unmap(texture: *mut Texture) {
    // SAFETY: as the caller promises.
    unsafe { &*texture }.unmap();
}

/// # Safety
/// See [`texture_create`]. The textures may be the same.
pub unsafe fn copy_texture(
    device: *mut Device,
    destination: *mut Texture,
    source: *mut Texture,
    region: Region,
) {
    // SAFETY: as the caller promises.
    if let Err(reason) = unsafe { copy(&*device, destination, source, region) } {
        if let Some(reason) = reason {
            host::log(LOG_ERROR, reason);
        }
        host::log(LOG_ERROR, "device_copy_texture (GL) failed");
    }
}
