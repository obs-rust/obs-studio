//! Render targets and depth buffers: `libobs-opengl/gl-zstencil.c.h`, and
//! `device_set_render_target` with what goes with it in `gl-subsystem.c.h`.
//!
//! [`Target`] owns nothing. A texture or depth buffer that is destroyed takes
//! itself out of it first ([`forget_texture`], [`zstencil_destroy`]), so every
//! pointer in it is to a live object. In the C it stays there (#8040).
//!
//! A framebuffer object remembers what is attached to it, so that the same
//! target twice makes no call. It knows a depth buffer by [`DepthBuffer::id`]
//! and not by its address: a framebuffer can outlive a depth buffer that it
//! had, and a new one can get the same address.

use std::ffi::c_int;
use std::ptr;

use super::device::Device;
use super::textures::Texture;

/// `struct gs_zstencil_buffer`
#[expect(dead_code, reason = "only stubs here")]
pub struct DepthBuffer {
    /// Never used twice by a device.
    id: u64,
    device: *mut Device,
}

/// What a device draws to.
pub struct Target {
    /// Null for the swap chain.
    pub texture: *mut Texture,
    pub side: c_int,
    pub depth: *mut DepthBuffer,
    /// The texture whose framebuffer GL draws to, or null for the one of the
    /// window. Not always [`Target::texture`]: that is also set when GL fails.
    pub bound: *mut Texture,
    /// `enum gs_color_space`
    pub color_space: c_int,
    /// Belongs to the GL context, and not to the target.
    pub framebuffer_srgb: bool,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            texture: ptr::null_mut(),
            side: 0,
            depth: ptr::null_mut(),
            bound: ptr::null_mut(),
            color_space: 0,
            framebuffer_srgb: false,
        }
    }
}

/// `device_zstencil_create`. Null if GL reports an error, which is logged.
///
/// # Safety
/// For all functions here: a handle is null or live, and not null where the C
/// needs one. No two threads use the device at once, its context is current,
/// and it outlives its objects.
pub unsafe fn zstencil_create(
    _device: *mut Device,
    _width: u32,
    _height: u32,
    _format: c_int,
) -> *mut DepthBuffer {
    todo!()
}

/// `gs_zstencil_destroy`. It is no longer a target after this.
///
/// # Safety
/// See [`zstencil_create`]. The handle is no longer live after this.
pub unsafe fn zstencil_destroy(_buffer: *mut DepthBuffer) {
    todo!()
}

/// The part of `gs_texture_destroy` for the target. GL itself goes back to
/// the framebuffer of the window when the bound one is deleted.
///
/// # Safety
/// See [`zstencil_create`].
pub unsafe fn forget_texture(_device: *mut Device, _texture: *mut Texture) {
    todo!()
}

/// `device_set_render_target`, and `device_set_render_target_with_color_space`
/// with a color space.
///
/// # Safety
/// See [`zstencil_create`].
pub unsafe fn set_render_target(
    _device: *mut Device,
    _texture: *mut Texture,
    _depth: *mut DepthBuffer,
    _color_space: Option<c_int>,
) {
    todo!()
}

/// `device_set_cube_render_target`. Each side is attached. The C attaches only
/// the first one (#8040).
///
/// # Safety
/// See [`zstencil_create`].
pub unsafe fn set_cube_render_target(
    _device: *mut Device,
    _texture: *mut Texture,
    _side: c_int,
    _depth: *mut DepthBuffer,
) {
    todo!()
}

/// `device_enable_framebuffer_srgb`
///
/// # Safety
/// See [`zstencil_create`].
pub unsafe fn enable_framebuffer_srgb(_device: *mut Device, _enable: bool) {
    todo!()
}
