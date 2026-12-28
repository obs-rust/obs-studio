//! [`PORT`]: the port's textures, samplers and staging surfaces behind the
//! same table as the C's.

use core::ffi::{c_char, c_int, c_void};

use obs_c_oracle::gl_textures::GlTextures;

use super::gl_port::device::{CopyMethod, Device};
use super::gl_port::gl::Gl;
use super::gl_port::textures::{Region, Shape};
use super::gl_port::{samplers, stagesurf, textures};

type Handle = *mut c_void;

unsafe extern "C" fn set_log(_: Option<extern "C" fn(c_int, *const c_char)>) {}

/// `field = |args| call`, as functions of the C ABI.
macro_rules! table {
    ($($field:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? = $call:expr;)*) => {
        $(unsafe extern "C" fn $field($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the tests keep the contract of the C functions.
            unsafe { $call }
        })*
        pub const PORT: GlTextures = GlTextures { set_log, $($field),* };
    };
}

table! {
    device_new(copy_type: c_int) -> Handle = {
        let method = match copy_type {
            0 => CopyMethod::Arb,
            1 => CopyMethod::Nv,
            _ => CopyMethod::Framebuffer,
        };
        Box::into_raw(Box::new(Device::new(Gl::current(), false, method))).cast()
    };
    device_free(device: Handle) = drop(Box::from_raw(device.cast::<Device>()));
    texture_create(device: Handle, width: u32, height: u32, color_format: c_int, levels: u32, data: *const *const u8, flags: u32) -> Handle = textures::texture_create(device.cast(), Shape::Flat { width, height }, color_format, levels, data, flags).cast();
    voltexture_create(device: Handle, width: u32, height: u32, depth: u32, color_format: c_int, levels: u32, data: *const *const u8, flags: u32) -> Handle = textures::texture_create(device.cast(), Shape::Volume { width, height, depth }, color_format, levels, data, flags).cast();
    cubetexture_create(device: Handle, size: u32, color_format: c_int, levels: u32, data: *const *const u8, flags: u32) -> Handle = textures::texture_create(device.cast(), Shape::Cube { size }, color_format, levels, data, flags).cast();
    texture_destroy(tex: Handle) = textures::texture_destroy(tex.cast());
    cubetexture_destroy(cubetex: Handle) = textures::texture_destroy(cubetex.cast());
    voltexture_destroy(voltex: Handle) = textures::texture_destroy(voltex.cast());
    texture_get_width(tex: *const c_void) -> u32 = textures::texture_size(tex.cast(), "gs_texture_get_width").0;
    texture_get_height(tex: *const c_void) -> u32 = textures::texture_size(tex.cast(), "gs_texture_get_height").1;
    texture_get_color_format(tex: *const c_void) -> c_int = textures::texture_format(tex.cast());
    cubetexture_get_color_format(cubetex: *const c_void) -> c_int = textures::texture_format(cubetex.cast());
    cubetexture_get_size(cubetex: *const c_void) -> u32 = textures::cubetexture_size(cubetex.cast());
    get_texture_type(texture: *const c_void) -> c_int = textures::texture_type(texture.cast());
    texture_is_rect(tex: *const c_void) -> bool = textures::texture_is_rect(tex.cast());
    texture_get_obj(tex: Handle) -> Handle = textures::texture_object(tex.cast());
    texture_map(tex: Handle, ptr: *mut *mut u8, linesize: *mut u32) -> bool = { let Some((address, pitch)) = textures::texture_map(tex.cast()) else { return false; }; ptr.write(address); linesize.write(pitch); true };
    texture_unmap(tex: Handle) = textures::texture_unmap(tex.cast());
    copy_texture(device: Handle, dst: Handle, src: Handle) = { let region = Region { to: (0, 0), from: (0, 0), size: (0, 0) }; textures::copy_texture(device.cast(), dst.cast(), src.cast(), region); };
    copy_texture_region(device: Handle, dst: Handle, dst_x: u32, dst_y: u32, src: Handle, src_x: u32, src_y: u32, src_w: u32, src_h: u32) = { let region = Region { to: (dst_x, dst_y), from: (src_x, src_y), size: (src_w, src_h) }; textures::copy_texture(device.cast(), dst.cast(), src.cast(), region); };
    stagesurface_create(device: Handle, width: u32, height: u32, color_format: c_int) -> Handle = stagesurf::stagesurface_create(device.cast(), width, height, color_format).cast();
    stagesurface_destroy(stagesurf: Handle) = stagesurf::stagesurface_destroy(stagesurf.cast());
    stagesurface_get_width(stagesurf: *const c_void) -> u32 = stagesurf::stagesurface_size(stagesurf.cast()).0;
    stagesurface_get_height(stagesurf: *const c_void) -> u32 = stagesurf::stagesurface_size(stagesurf.cast()).1;
    stagesurface_get_color_format(stagesurf: *const c_void) -> c_int = stagesurf::stagesurface_format(stagesurf.cast());
    stagesurface_map(stagesurf: Handle, data: *mut *mut u8, linesize: *mut u32) -> bool = { let Some((address, pitch)) = stagesurf::stagesurface_map(stagesurf.cast()) else { return false; }; data.write(address); linesize.write(pitch); true };
    stagesurface_unmap(stagesurf: Handle) = stagesurf::stagesurface_unmap(stagesurf.cast());
    stage_texture(device: Handle, dst: Handle, src: Handle) = stagesurf::stage_texture(device.cast(), dst.cast(), src.cast(), cfg!(target_os = "macos"));
    stage_texture_macos(device: Handle, dst: Handle, src: Handle) =
        stagesurf::stage_texture(device.cast(), dst.cast(), src.cast(), true);
    samplerstate_create(device: Handle, info: *const c_void) -> Handle = samplers::samplerstate_create(device.cast(), info.cast()).cast();
    samplerstate_destroy(samplerstate: Handle) = samplers::samplerstate_destroy(samplerstate.cast());
}
