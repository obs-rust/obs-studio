//! The exports the C module has on every platform, in the order of
//! `struct gs_exports` (`libobs/graphics/graphics-internal.h`).
//!
//! Identity, vertex and index buffers and GPU timers are implemented. The rest
//! are placeholders that report failure: null, `false` or 0, and leave their
//! out parameters alone. `device_create` is one of those, so no caller has a
//! device to call the others with.
//!
//! C enums are `c_int`. `tests/opengl/surface.rs` compares every signature
//! with the C header.

use std::ffi::{c_char, c_int, c_void};

pub use super::buffers::gs_vb_data;
pub use super::samplers::gs_sampler_info;
use super::textures::{Region, Shape};
use super::{buffers, samplers, stagesurf, textures, timers};

/// `GS_DEVICE_OPENGL` of `libobs/graphics/graphics.h`.
pub const GS_DEVICE_OPENGL: c_int = 1;
/// `GS_ERROR_NOT_SUPPORTED` of `libobs/graphics/graphics.h`.
pub const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// Types the exports take only by pointer and do not look into yet. A slice
/// that needs a layout replaces the type here.
macro_rules! opaque {
    ($($name:ident),* $(,)?) => {$(
        #[repr(C)]
        pub struct $name {
            _private: [u8; 0],
        }
    )*};
}

opaque!(
    gs_device_t,
    gs_indexbuffer_t,
    gs_init_data,
    gs_rect,
    gs_samplerstate_t,
    gs_shader_param_info,
    gs_shader_t,
    gs_sparam_t,
    gs_stagesurf_t,
    gs_swapchain_t,
    gs_sync_t,
    gs_texture_t,
    gs_timer_range_t,
    gs_timer_t,
    gs_vertbuffer_t,
    gs_zstencil_t,
    matrix3,
    matrix4,
    vec2,
    vec3,
    vec4,
);

#[unsafe(no_mangle)]
pub extern "C" fn device_get_name() -> *const c_char {
    c"OpenGL".as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn gpu_get_driver_version() -> *const c_char {
    std::ptr::null()
}

#[unsafe(no_mangle)]
pub extern "C" fn gpu_get_renderer() -> *const c_char {
    std::ptr::null()
}

#[unsafe(no_mangle)]
pub extern "C" fn gpu_get_dmem() -> u64 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gpu_get_smem() -> u64 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_type() -> c_int {
    GS_DEVICE_OPENGL
}

#[unsafe(no_mangle)]
pub extern "C" fn device_preprocessor_name() -> *const c_char {
    c"_OPENGL".as_ptr()
}

/// Fails until the device slice: `gs_create()` then destroys its context and
/// returns the error, and nothing calls the other exports.
///
/// # Safety
///
/// `device` is null or valid to write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_create(device: *mut *mut gs_device_t, _adapter: u32) -> c_int {
    if !device.is_null() {
        // SAFETY: not null, so valid to write by this function's contract.
        unsafe { device.write(std::ptr::null_mut()) };
    }
    GS_ERROR_NOT_SUPPORTED
}

#[unsafe(no_mangle)]
pub extern "C" fn device_destroy(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_enter_context(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_leave_context(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_device_obj(_device: *mut gs_device_t) -> *mut c_void {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_swapchain_create(
    _device: *mut gs_device_t,
    _data: *const gs_init_data,
) -> *mut gs_swapchain_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_resize(_device: *mut gs_device_t, _x: u32, _y: u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_color_space(_device: *mut gs_device_t) -> c_int {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_update_color_space(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_size(_device: *const gs_device_t, _x: *mut u32, _y: *mut u32) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_width(_device: *const gs_device_t) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_height(_device: *const gs_device_t) -> u32 {
    0
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: c_int,
    levels: u32,
    data: *mut *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_create(
            device.cast(),
            Shape::Flat { width, height },
            color_format,
            levels,
            data.cast_const(),
            flags,
        )
        .cast()
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_cubetexture_create(
    device: *mut gs_device_t,
    size: u32,
    color_format: c_int,
    levels: u32,
    data: *mut *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_create(
            device.cast(),
            Shape::Cube { size },
            color_format,
            levels,
            data.cast_const(),
            flags,
        )
        .cast()
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_voltexture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    depth: u32,
    color_format: c_int,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_create(
            device.cast(),
            Shape::Volume {
                width,
                height,
                depth,
            },
            color_format,
            levels,
            data,
            flags,
        )
        .cast()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn device_zstencil_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _format: c_int,
) -> *mut gs_zstencil_t {
    std::ptr::null_mut()
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stagesurface_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: c_int,
) -> *mut gs_stagesurf_t {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe { stagesurf::stagesurface_create(device.cast(), width, height, color_format).cast() }
}

/// # Safety
/// The contract of [`samplers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_samplerstate_create(
    device: *mut gs_device_t,
    info: *const gs_sampler_info,
) -> *mut gs_samplerstate_t {
    // SAFETY: the caller keeps the contract of `samplers`.
    unsafe { samplers::samplerstate_create(device.cast(), info).cast() }
}

#[unsafe(no_mangle)]
pub extern "C" fn device_vertexshader_create(
    _device: *mut gs_device_t,
    _shader: *const c_char,
    _file: *const c_char,
    _error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_pixelshader_create(
    _device: *mut gs_device_t,
    _shader: *const c_char,
    _file: *const c_char,
    _error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    std::ptr::null_mut()
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_vertexbuffer_create(
    device: *mut gs_device_t,
    data: *mut gs_vb_data,
    flags: u32,
) -> *mut gs_vertbuffer_t {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::vertexbuffer_create(device.cast(), data, flags).cast() }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_indexbuffer_create(
    device: *mut gs_device_t,
    ty: c_int,
    indices: *mut c_void,
    num: usize,
    flags: u32,
) -> *mut gs_indexbuffer_t {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_create(device.cast(), ty, indices, num, flags).cast() }
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_timer_create(device: *mut gs_device_t) -> *mut gs_timer_t {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::timer_create(device.cast()).cast() }
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_timer_range_create(
    device: *mut gs_device_t,
) -> *mut gs_timer_range_t {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::range_create(device.cast()).cast() }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_texture_type(texture: *const gs_texture_t) -> c_int {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_type(texture.cast()) }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_vertexbuffer(
    device: *mut gs_device_t,
    vertbuffer: *mut gs_vertbuffer_t,
) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::load_vertexbuffer(device.cast(), vertbuffer.cast()) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_indexbuffer(
    device: *mut gs_device_t,
    indexbuffer: *mut gs_indexbuffer_t,
) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::load_indexbuffer(device.cast(), indexbuffer.cast()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_texture(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _unit: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_texture_srgb(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _unit: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_samplerstate(
    _device: *mut gs_device_t,
    _samplerstate: *mut gs_samplerstate_t,
    _unit: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_vertexshader(
    _device: *mut gs_device_t,
    _vertshader: *mut gs_shader_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_pixelshader(
    _device: *mut gs_device_t,
    _pixelshader: *mut gs_shader_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_default_samplerstate(
    _device: *mut gs_device_t,
    _b_3d: bool,
    _unit: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_vertex_shader(_device: *const gs_device_t) -> *mut gs_shader_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_pixel_shader(_device: *const gs_device_t) -> *mut gs_shader_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_render_target(_device: *const gs_device_t) -> *mut gs_texture_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_zstencil_target(_device: *const gs_device_t) -> *mut gs_zstencil_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_render_target(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_render_target_with_color_space(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
    _space: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_cube_render_target(
    _device: *mut gs_device_t,
    _cubetex: *mut gs_texture_t,
    _side: c_int,
    _zstencil: *mut gs_zstencil_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_framebuffer_srgb(_device: *mut gs_device_t, _enable: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_framebuffer_srgb_enabled(_device: *mut gs_device_t) -> bool {
    false
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_copy_texture(
    device: *mut gs_device_t,
    dst: *mut gs_texture_t,
    src: *mut gs_texture_t,
) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        let region = Region {
            to: (0, 0),
            from: (0, 0),
            size: (0, 0),
        };
        textures::copy_texture(device.cast(), dst.cast(), src.cast(), region);
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_copy_texture_region(
    device: *mut gs_device_t,
    dst: *mut gs_texture_t,
    dst_x: u32,
    dst_y: u32,
    src: *mut gs_texture_t,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        let region = Region {
            to: (dst_x, dst_y),
            from: (src_x, src_y),
            size: (src_w, src_h),
        };
        textures::copy_texture(device.cast(), dst.cast(), src.cast(), region);
    }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stage_texture(
    device: *mut gs_device_t,
    dst: *mut gs_stagesurf_t,
    src: *mut gs_texture_t,
) {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe {
        stagesurf::stage_texture(
            device.cast(),
            dst.cast(),
            src.cast(),
            cfg!(target_os = "macos"),
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn device_begin_frame(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_begin_scene(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_draw(
    _device: *mut gs_device_t,
    _draw_mode: c_int,
    _start_vert: u32,
    _num_verts: u32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_end_scene(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_swapchain(
    _device: *mut gs_device_t,
    _swaphchain: *mut gs_swapchain_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_clear(
    _device: *mut gs_device_t,
    _clear_flags: u32,
    _color: *const vec4,
    _depth: f32,
    _stencil: u8,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_is_present_ready(_device: *mut gs_device_t) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_present(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_flush(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_cull_mode(_device: *mut gs_device_t, _mode: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_cull_mode(_device: *const gs_device_t) -> c_int {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_blending(_device: *mut gs_device_t, _enable: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_depth_test(_device: *mut gs_device_t, _enable: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_stencil_test(_device: *mut gs_device_t, _enable: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_stencil_write(_device: *mut gs_device_t, _enable: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_color(
    _device: *mut gs_device_t,
    _red: bool,
    _green: bool,
    _blue: bool,
    _alpha: bool,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_function(_device: *mut gs_device_t, _src: c_int, _dest: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_function_separate(
    _device: *mut gs_device_t,
    _src_c: c_int,
    _dest_c: c_int,
    _src_a: c_int,
    _dest_a: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_op(_device: *mut gs_device_t, _op: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_depth_function(_device: *mut gs_device_t, _test: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_stencil_function(_device: *mut gs_device_t, _side: c_int, _test: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_stencil_op(
    _device: *mut gs_device_t,
    _side: c_int,
    _fail: c_int,
    _zfail: c_int,
    _zpass: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_viewport(
    _device: *mut gs_device_t,
    _x: c_int,
    _y: c_int,
    _width: c_int,
    _height: c_int,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_viewport(_device: *const gs_device_t, _rect: *mut gs_rect) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_scissor_rect(_device: *mut gs_device_t, _rect: *const gs_rect) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_ortho(
    _device: *mut gs_device_t,
    _left: f32,
    _right: f32,
    _top: f32,
    _bottom: f32,
    _znear: f32,
    _zfar: f32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_frustum(
    _device: *mut gs_device_t,
    _left: f32,
    _right: f32,
    _top: f32,
    _bottom: f32,
    _znear: f32,
    _zfar: f32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_projection_push(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_projection_pop(_device: *mut gs_device_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_swapchain_destroy(_swapchain: *mut gs_swapchain_t) {}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_destroy(tex: *mut gs_texture_t) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_destroy(tex.cast());
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_width(tex: *const gs_texture_t) -> u32 {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_size(tex.cast(), "gs_texture_get_width").0 }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_height(tex: *const gs_texture_t) -> u32 {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_size(tex.cast(), "gs_texture_get_height").1 }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_color_format(tex: *const gs_texture_t) -> c_int {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_format(tex.cast()) }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_map(
    tex: *mut gs_texture_t,
    ptr: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        let Some((address, pitch)) = textures::texture_map(tex.cast()) else {
            return false;
        };
        ptr.write(address);
        linesize.write(pitch);
        true
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_unmap(tex: *mut gs_texture_t) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_unmap(tex.cast());
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_is_rect(tex: *const gs_texture_t) -> bool {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_is_rect(tex.cast()) }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_obj(tex: *const gs_texture_t) -> *mut c_void {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_object(tex.cast()) }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_destroy(cubetex: *mut gs_texture_t) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_destroy(cubetex.cast());
    }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_get_size(cubetex: *const gs_texture_t) -> u32 {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::cubetexture_size(cubetex.cast()) }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_get_color_format(cubetex: *const gs_texture_t) -> c_int {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe { textures::texture_format(cubetex.cast()) }
}

/// # Safety
/// The contract of [`textures`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_destroy(voltex: *mut gs_texture_t) {
    // SAFETY: the caller keeps the contract of `textures`.
    unsafe {
        textures::texture_destroy(voltex.cast());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_width(_voltex: *const gs_texture_t) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_height(_voltex: *const gs_texture_t) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_depth(_voltex: *const gs_texture_t) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_color_format(_voltex: *const gs_texture_t) -> c_int {
    0
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_destroy(stagesurf: *mut gs_stagesurf_t) {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe {
        stagesurf::stagesurface_destroy(stagesurf.cast());
    }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_width(stagesurf: *const gs_stagesurf_t) -> u32 {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe { stagesurf::stagesurface_size(stagesurf.cast()).0 }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_height(stagesurf: *const gs_stagesurf_t) -> u32 {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe { stagesurf::stagesurface_size(stagesurf.cast()).1 }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_color_format(
    stagesurf: *const gs_stagesurf_t,
) -> c_int {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe { stagesurf::stagesurface_format(stagesurf.cast()) }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_map(
    stagesurf: *mut gs_stagesurf_t,
    data: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe {
        let Some((address, pitch)) = stagesurf::stagesurface_map(stagesurf.cast()) else {
            return false;
        };
        data.write(address);
        linesize.write(pitch);
        true
    }
}

/// # Safety
/// The contract of [`stagesurf`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_unmap(stagesurf: *mut gs_stagesurf_t) {
    // SAFETY: the caller keeps the contract of `stagesurf`.
    unsafe {
        stagesurf::stagesurface_unmap(stagesurf.cast());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_zstencil_destroy(_zstencil: *mut gs_zstencil_t) {}

/// # Safety
/// The contract of [`samplers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_samplerstate_destroy(samplerstate: *mut gs_samplerstate_t) {
    // SAFETY: the caller keeps the contract of `samplers`.
    unsafe {
        samplers::samplerstate_destroy(samplerstate.cast());
    }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_destroy(vertbuffer: *mut gs_vertbuffer_t) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::vertexbuffer_destroy(vertbuffer.cast()) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_flush(vertbuffer: *mut gs_vertbuffer_t) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::vertexbuffer_flush(vertbuffer.cast(), std::ptr::null()) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_flush_direct(
    vertbuffer: *mut gs_vertbuffer_t,
    data: *const gs_vb_data,
) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::vertexbuffer_flush(vertbuffer.cast(), data) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_get_data(
    vertbuffer: *const gs_vertbuffer_t,
) -> *mut gs_vb_data {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::vertexbuffer_data(vertbuffer.cast()) }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_destroy(indexbuffer: *mut gs_indexbuffer_t) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_destroy(indexbuffer.cast()) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_flush(indexbuffer: *mut gs_indexbuffer_t) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_flush(indexbuffer.cast(), None) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_flush_direct(
    indexbuffer: *mut gs_indexbuffer_t,
    data: *const c_void,
) {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_flush(indexbuffer.cast(), Some(data)) };
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_data(
    indexbuffer: *const gs_indexbuffer_t,
) -> *mut c_void {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_data(indexbuffer.cast()) }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_num_indices(
    indexbuffer: *const gs_indexbuffer_t,
) -> usize {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_len(indexbuffer.cast()) }
}

/// # Safety
/// The contract of [`buffers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_type(indexbuffer: *const gs_indexbuffer_t) -> c_int {
    // SAFETY: the caller keeps the contract of `buffers`.
    unsafe { buffers::indexbuffer_type(indexbuffer.cast()) }
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_destroy(timer: *mut gs_timer_t) {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::timer_destroy(timer.cast()) };
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_begin(timer: *mut gs_timer_t) {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::timer_begin(timer.cast()) };
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_end(timer: *mut gs_timer_t) {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::timer_end(timer.cast()) };
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_get_data(timer: *mut gs_timer_t, ticks: *mut u64) -> bool {
    // SAFETY: the caller keeps the contract of `timers`, and
    // `ticks` is a live out parameter.
    unsafe {
        let Some(time) = timers::timer_ticks(timer.cast()) else {
            return false;
        };
        ticks.write(time);
    }
    true
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_destroy(range: *mut gs_timer_range_t) {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::range_destroy(range.cast()) };
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_begin(range: *mut gs_timer_range_t) -> bool {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::range_begin(range.cast()) };
    true
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_end(range: *mut gs_timer_range_t) -> bool {
    // SAFETY: the caller keeps the contract of `timers`.
    unsafe { timers::range_end(range.cast()) };
    true
}

/// # Safety
/// The contract of [`timers`], and out parameters are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_get_data(
    range: *mut gs_timer_range_t,
    disjoint: *mut bool,
    frequency: *mut u64,
) -> bool {
    // SAFETY: the caller keeps the contract of `timers`, and
    // the out parameters are live.
    unsafe {
        disjoint.write(timers::range_is_disjoint(range.cast()));
        // Ticks per second.
        frequency.write(1_000_000_000);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_destroy(_shader: *mut gs_shader_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_num_params(_shader: *const gs_shader_t) -> c_int {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_by_idx(
    _shader: *mut gs_shader_t,
    _param: u32,
) -> *mut gs_sparam_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_by_name(
    _shader: *mut gs_shader_t,
    _name: *const c_char,
) -> *mut gs_sparam_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_viewproj_matrix(_shader: *const gs_shader_t) -> *mut gs_sparam_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_world_matrix(_shader: *const gs_shader_t) -> *mut gs_sparam_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_info(
    _param: *const gs_sparam_t,
    _info: *mut gs_shader_param_info,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_bool(_param: *mut gs_sparam_t, _val: bool) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_float(_param: *mut gs_sparam_t, _val: f32) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_int(_param: *mut gs_sparam_t, _val: c_int) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_matrix3(_param: *mut gs_sparam_t, _val: *const matrix3) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_matrix4(_param: *mut gs_sparam_t, _val: *const matrix4) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec2(_param: *mut gs_sparam_t, _val: *const vec2) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec3(_param: *mut gs_sparam_t, _val: *const vec3) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec4(_param: *mut gs_sparam_t, _val: *const vec4) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_texture(_param: *mut gs_sparam_t, _val: *mut gs_texture_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_val(_param: *mut gs_sparam_t, _val: *const c_void, _size: usize) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_default(_param: *mut gs_sparam_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_next_sampler(
    _param: *mut gs_sparam_t,
    _sampler: *mut gs_samplerstate_t,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_nv12_available(_device: *mut gs_device_t) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_p010_available(_device: *mut gs_device_t) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_max_texture_size(_device: *mut gs_device_t) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_is_monitor_hdr(_device: *mut gs_device_t, _monitor: *mut c_void) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_debug_marker_begin(
    _device: *mut gs_device_t,
    _markername: *const c_char,
    _color: *const f32,
) {
}

#[unsafe(no_mangle)]
pub extern "C" fn device_debug_marker_end(_device: *mut gs_device_t) {}
