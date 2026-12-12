//! The `struct gs_exports` surface of the D3D11 backend
//! (`libobs/graphics/graphics-internal.h`), in the C struct's order.
//!
//! `load_graphics_imports()` (`libobs/graphics/graphics-imports.c.h`) resolves
//! every `GRAPHICS_IMPORT` symbol from the loaded module and fails
//! `gs_create()` on the first miss; the `GRAPHICS_IMPORT_OPTIONAL` symbols may
//! be absent and are deliberately not declared here (the C backend does not
//! export `gpu_get_renderer` & co. either). The two Windows-only hard-required
//! entries come from `libobs/graphics/graphics-imports-windows.h`;
//! `device_enum_adapters` is optional in the loader but required by #6531.
//!
//! Slice 1: the device-identity exports are implemented; every other export
//! is a `todo!()` stub pinning the name and ABI surface. Parameter names
//! mirror the C originals (typos included) behind a leading underscore until
//! each export is implemented.

use std::ffi::{c_char, c_int, c_void};

// Graphics lifecycle error codes for all target builds (libobs/graphics/graphics.h).
pub const GS_SUCCESS: c_int = 0;
pub const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// Opaque libobs handle, `typedef struct gs_<x> gs_<x>_t` in `libobs/graphics/graphics.h`.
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
    gs_swapchain_t,
    gs_texture_t,
    gs_zstencil_t,
    gs_stagesurf_t,
    gs_samplerstate_t,
    gs_shader_t,
    gs_vertbuffer_t,
    gs_indexbuffer_t,
    gs_timer_t,
    gs_timer_range_t,
    gs_sparam_t,
);

// Pointer-only structs of the required surface: the exports take them by
// pointer and never touch them here, so the real layouts land with the
// slices that implement the paths using them.

/// `struct gs_init_data` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_init_data {
    _private: [u8; 0],
}

/// `struct gs_sampler_info` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_sampler_info {
    _private: [u8; 0],
}

/// `struct gs_vb_data` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_vb_data {
    _private: [u8; 0],
}

/// `struct gs_rect` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_rect {
    _private: [u8; 0],
}

/// `struct gs_shader_param_info` of `libobs/graphics/graphics.h`.
#[repr(C)]
pub struct gs_shader_param_info {
    _private: [u8; 0],
}

/// `struct vec2` of `libobs/graphics/vec2.h`.
#[repr(C)]
pub struct vec2 {
    _private: [u8; 0],
}

/// `struct vec3` of `libobs/graphics/vec3.h`.
#[repr(C)]
pub struct vec3 {
    _private: [u8; 0],
}

/// `struct vec4` of `libobs/graphics/vec4.h`.
#[repr(C)]
pub struct vec4 {
    _private: [u8; 0],
}

/// `struct matrix3` of `libobs/graphics/matrix3.h`.
#[repr(C)]
pub struct matrix3 {
    _private: [u8; 0],
}

/// `struct matrix4` of `libobs/graphics/matrix4.h`.
#[repr(C)]
pub struct matrix4 {
    _private: [u8; 0],
}

// The `enum gs_*` parameters and results of the surface; C enums are `int`
// on every supported platform.

/// `enum gs_color_space` of `libobs/graphics/graphics.h`.
pub type gs_color_space = c_int;
/// `enum gs_color_format` of `libobs/graphics/graphics.h`.
pub type gs_color_format = c_int;
/// `enum gs_zstencil_format` of `libobs/graphics/graphics.h`.
pub type gs_zstencil_format = c_int;
/// `enum gs_index_type` of `libobs/graphics/graphics.h`.
pub type gs_index_type = c_int;
/// `enum gs_texture_type` of `libobs/graphics/graphics.h`.
pub type gs_texture_type = c_int;
/// `enum gs_draw_mode` of `libobs/graphics/graphics.h`.
pub type gs_draw_mode = c_int;
/// `enum gs_cull_mode` of `libobs/graphics/graphics.h`.
pub type gs_cull_mode = c_int;
/// `enum gs_blend_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_type = c_int;
/// `enum gs_blend_op_type` of `libobs/graphics/graphics.h`.
pub type gs_blend_op_type = c_int;
/// `enum gs_depth_test` of `libobs/graphics/graphics.h`.
pub type gs_depth_test = c_int;
/// `enum gs_stencil_side` of `libobs/graphics/graphics.h`.
pub type gs_stencil_side = c_int;
/// `enum gs_stencil_op_type` of `libobs/graphics/graphics.h`.
pub type gs_stencil_op_type = c_int;

/// `GS_DEVICE_DIRECT3D_11` of `libobs/graphics/graphics.h`, the value
/// `device_get_type()` returns.
pub const GS_DEVICE_DIRECT3D_11: c_int = 2;

// --- Device identity and lifecycle ---------------------------------------

// The identity values below are the C backend's, from
// `libobs-d3d11/d3d11-subsystem.cpp.hpp` (`device_get_name` /
// `device_get_type` / `device_preprocessor_name`, lines 924-937).

#[unsafe(no_mangle)]
pub extern "C" fn device_get_name() -> *const c_char {
    c"Direct3D 11".as_ptr().cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_type() -> c_int {
    GS_DEVICE_DIRECT3D_11
}

/// `device_enum_adapters` of the loader's optional list, required by #6531:
/// the C backend's `EnumD3DAdapters` walks the DXGI factory and hands every
/// non-Microsoft-basic adapter to `callback`.
///
/// # Safety
/// `data` is valid for as long as `callback` uses it, and `callback` - when
/// `Some` - is a valid function pointer. C calls through both unchecked; the
/// loader validates the callback before reaching the export.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enum_adapters(
    _device: *mut gs_device_t,
    callback: Option<unsafe extern "C" fn(*mut c_void, *const c_char, u32) -> bool>,
    data: *mut c_void,
) -> bool {
    // C ignores `device` (`UNUSED_PARAMETER`). The C backend builds on
    // Windows only, so elsewhere this module is never the active renderer:
    // report failure so the dispatcher falls back to "Default".
    #[cfg(windows)]
    {
        // SAFETY: the caller owns `data` for the duration of the call and
        // validates the callback before reaching the export.
        unsafe { super::dxgi::enum_adapters(callback, data) }
    }
    #[cfg(not(windows))]
    {
        let _ = (callback, data);
        false
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn device_preprocessor_name() -> *const c_char {
    c"_D3D11".as_ptr().cast()
}

/// C's `device_create` (`d3d11-subsystem.cpp.hpp:1431-1455`).
///
/// # Safety
/// `device` is a valid out-param; C writes the handle there unchecked.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_create(device: *mut *mut gs_device_t, adapter: u32) -> c_int {
    // The C backend builds on Windows only, so elsewhere this module is never
    // the active renderer: report failure rather than abort inside extern "C"
    // (the loader fails `gs_create()`, matching a missing create).
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::create(device, adapter) }
    }
    #[cfg(not(windows))]
    {
        let _ = adapter;
        // SAFETY: `device` is a valid out-param; C parity for any failed
        // create: leave *device NULL and return GS_ERROR_NOT_SUPPORTED.
        unsafe { *device = std::ptr::null_mut() };
        GS_ERROR_NOT_SUPPORTED
    }
}

/// C's `delete device` (`d3d11-subsystem.cpp.hpp:1457-1460`).
///
/// # Safety
/// `device` is NULL or a handle `device_create` above allocated and has not
/// freed yet; `destroy` frees exactly what `create` allocated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_destroy(device: *mut gs_device_t) {
    // The C backend builds on Windows only, so elsewhere this module never
    // holds a device: a no-op rather than abort inside extern "C", matching
    // C's `delete nullptr`.
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::destroy(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enter_context(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_leave_context(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_device_obj(_device: *mut gs_device_t) -> *mut c_void {
    todo!()
}

// --- Device resources ------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_swapchain_create(
    _device: *mut gs_device_t,
    _data: *const gs_init_data,
) -> *mut gs_swapchain_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_resize(_device: *mut gs_device_t, _x: u32, _y: u32) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_color_space(_device: *mut gs_device_t) -> gs_color_space {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_update_color_space(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_size(_device: *const gs_device_t, _x: *mut u32, _y: *mut u32) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_width(_device: *const gs_device_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_height(_device: *const gs_device_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_texture_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _color_format: gs_color_format,
    _levels: u32,
    _data: *const *const u8,
    _flags: u32,
) -> *mut gs_texture_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_cubetexture_create(
    _device: *mut gs_device_t,
    _size: u32,
    _color_format: gs_color_format,
    _levels: u32,
    _data: *const *const u8,
    _flags: u32,
) -> *mut gs_texture_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_voltexture_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _depth: u32,
    _color_format: gs_color_format,
    _levels: u32,
    _data: *const *const u8,
    _flags: u32,
) -> *mut gs_texture_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_zstencil_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _format: gs_zstencil_format,
) -> *mut gs_zstencil_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_stagesurface_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _color_format: gs_color_format,
) -> *mut gs_stagesurf_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_samplerstate_create(
    _device: *mut gs_device_t,
    _info: *const gs_sampler_info,
) -> *mut gs_samplerstate_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_vertexshader_create(
    _device: *mut gs_device_t,
    _shader: *const c_char,
    _file: *const c_char,
    _error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_pixelshader_create(
    _device: *mut gs_device_t,
    _shader: *const c_char,
    _file: *const c_char,
    _error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_vertexbuffer_create(
    _device: *mut gs_device_t,
    _data: *mut gs_vb_data,
    _flags: u32,
) -> *mut gs_vertbuffer_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_indexbuffer_create(
    _device: *mut gs_device_t,
    _type: gs_index_type,
    _indices: *mut c_void,
    _num: usize,
    _flags: u32,
) -> *mut gs_indexbuffer_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_timer_create(_device: *mut gs_device_t) -> *mut gs_timer_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_timer_range_create(_device: *mut gs_device_t) -> *mut gs_timer_range_t {
    todo!()
}

// --- Device state ----------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_get_texture_type(_texture: *const gs_texture_t) -> gs_texture_type {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_vertexbuffer(
    _device: *mut gs_device_t,
    _vertbuffer: *mut gs_vertbuffer_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_indexbuffer(
    _device: *mut gs_device_t,
    _indexbuffer: *mut gs_indexbuffer_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_texture(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _unit: c_int,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_samplerstate(
    _device: *mut gs_device_t,
    _samplerstate: *mut gs_samplerstate_t,
    _unit: c_int,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_vertexshader(
    _device: *mut gs_device_t,
    _vertshader: *mut gs_shader_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_pixelshader(
    _device: *mut gs_device_t,
    _pixelshader: *mut gs_shader_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_default_samplerstate(
    _device: *mut gs_device_t,
    _b_3d: bool,
    _unit: c_int,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_vertex_shader(_device: *const gs_device_t) -> *mut gs_shader_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_pixel_shader(_device: *const gs_device_t) -> *mut gs_shader_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_render_target(_device: *const gs_device_t) -> *mut gs_texture_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_zstencil_target(_device: *const gs_device_t) -> *mut gs_zstencil_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_render_target(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_render_target_with_color_space(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
    _space: gs_color_space,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_cube_render_target(
    _device: *mut gs_device_t,
    _cubetex: *mut gs_texture_t,
    _side: c_int,
    _zstencil: *mut gs_zstencil_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_framebuffer_srgb(_device: *mut gs_device_t, _enable: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_framebuffer_srgb_enabled(_device: *mut gs_device_t) -> bool {
    todo!()
}

// --- Device draw and present ------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_copy_texture(
    _device: *mut gs_device_t,
    _dst: *mut gs_texture_t,
    _src: *mut gs_texture_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_copy_texture_region(
    _device: *mut gs_device_t,
    _dst: *mut gs_texture_t,
    _dst_x: u32,
    _dst_y: u32,
    _src: *mut gs_texture_t,
    _src_x: u32,
    _src_y: u32,
    _src_w: u32,
    _src_h: u32,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_stage_texture(
    _device: *mut gs_device_t,
    _dst: *mut gs_stagesurf_t,
    _src: *mut gs_texture_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_begin_frame(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_begin_scene(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_draw(
    _device: *mut gs_device_t,
    _draw_mode: gs_draw_mode,
    _start_vert: u32,
    _num_verts: u32,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_end_scene(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_load_swapchain(
    _device: *mut gs_device_t,
    _swaphchain: *mut gs_swapchain_t,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_clear(
    _device: *mut gs_device_t,
    _clear_flags: u32,
    _color: *const vec4,
    _depth: f32,
    _stencil: u8,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_is_present_ready(_device: *mut gs_device_t) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_present(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_flush(_device: *mut gs_device_t) {
    todo!()
}

// --- Device raster and blend state ------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_set_cull_mode(_device: *mut gs_device_t, _mode: gs_cull_mode) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_cull_mode(_device: *const gs_device_t) -> gs_cull_mode {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_blending(_device: *mut gs_device_t, _enable: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_depth_test(_device: *mut gs_device_t, _enable: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_stencil_test(_device: *mut gs_device_t, _enable: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_stencil_write(_device: *mut gs_device_t, _enable: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_enable_color(
    _device: *mut gs_device_t,
    _red: bool,
    _green: bool,
    _blue: bool,
    _alpha: bool,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_function(
    _device: *mut gs_device_t,
    _src: gs_blend_type,
    _dest: gs_blend_type,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_function_separate(
    _device: *mut gs_device_t,
    _src_c: gs_blend_type,
    _dest_c: gs_blend_type,
    _src_a: gs_blend_type,
    _dest_a: gs_blend_type,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_blend_op(_device: *mut gs_device_t, _op: gs_blend_op_type) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_depth_function(_device: *mut gs_device_t, _test: gs_depth_test) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_stencil_function(
    _device: *mut gs_device_t,
    _side: gs_stencil_side,
    _test: gs_depth_test,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_stencil_op(
    _device: *mut gs_device_t,
    _side: gs_stencil_side,
    _fail: gs_stencil_op_type,
    _zfail: gs_stencil_op_type,
    _zpass: gs_stencil_op_type,
) {
    todo!()
}

// --- Device view ------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_set_viewport(
    _device: *mut gs_device_t,
    _x: c_int,
    _y: c_int,
    _width: c_int,
    _height: c_int,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_get_viewport(_device: *const gs_device_t, _rect: *mut gs_rect) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_set_scissor_rect(_device: *mut gs_device_t, _rect: *const gs_rect) {
    todo!()
}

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
    todo!()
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
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_projection_push(_device: *mut gs_device_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_projection_pop(_device: *mut gs_device_t) {
    todo!()
}

// --- Swapchain ---------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_swapchain_destroy(_swapchain: *mut gs_swapchain_t) {
    todo!()
}

// --- Textures ------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_destroy(_tex: *mut gs_texture_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_get_width(_tex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_get_height(_tex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_get_color_format(_tex: *const gs_texture_t) -> gs_color_format {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_map(
    _tex: *mut gs_texture_t,
    _ptr: *mut *mut u8,
    _linesize: *mut u32,
) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_unmap(_tex: *mut gs_texture_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_get_obj(_tex: *const gs_texture_t) -> *mut c_void {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_cubetexture_destroy(_cubetex: *mut gs_texture_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_cubetexture_get_size(_cubetex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_cubetexture_get_color_format(
    _cubetex: *const gs_texture_t,
) -> gs_color_format {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_destroy(_voltex: *mut gs_texture_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_width(_voltex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_height(_voltex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_depth(_voltex: *const gs_texture_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_voltexture_get_color_format(_voltex: *const gs_texture_t) -> gs_color_format {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_destroy(_stagesurf: *mut gs_stagesurf_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_get_width(_stagesurf: *const gs_stagesurf_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_get_height(_stagesurf: *const gs_stagesurf_t) -> u32 {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_get_color_format(
    _stagesurf: *const gs_stagesurf_t,
) -> gs_color_format {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_map(
    _stagesurf: *mut gs_stagesurf_t,
    _data: *mut *mut u8,
    _linesize: *mut u32,
) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_stagesurface_unmap(_stagesurf: *mut gs_stagesurf_t) {
    todo!()
}

// --- Zstencil and sampler states ------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_zstencil_destroy(_zstencil: *mut gs_zstencil_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_samplerstate_destroy(_samplerstate: *mut gs_samplerstate_t) {
    todo!()
}

// --- Vertex and index buffers ----------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_vertexbuffer_destroy(_vertbuffer: *mut gs_vertbuffer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_vertexbuffer_flush(_vertbuffer: *mut gs_vertbuffer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_vertexbuffer_flush_direct(
    _vertbuffer: *mut gs_vertbuffer_t,
    _data: *const gs_vb_data,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_vertexbuffer_get_data(_vertbuffer: *const gs_vertbuffer_t) -> *mut gs_vb_data {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_destroy(_indexbuffer: *mut gs_indexbuffer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_flush(_indexbuffer: *mut gs_indexbuffer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_flush_direct(
    _indexbuffer: *mut gs_indexbuffer_t,
    _data: *const c_void,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_get_data(_indexbuffer: *const gs_indexbuffer_t) -> *mut c_void {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_get_num_indices(_indexbuffer: *const gs_indexbuffer_t) -> usize {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_indexbuffer_get_type(_indexbuffer: *const gs_indexbuffer_t) -> gs_index_type {
    todo!()
}

// --- Timers ------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_destroy(_timer: *mut gs_timer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_begin(_timer: *mut gs_timer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_end(_timer: *mut gs_timer_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_get_data(_timer: *mut gs_timer_t, _ticks: *mut u64) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_range_destroy(_range: *mut gs_timer_range_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_range_begin(_range: *mut gs_timer_range_t) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_range_end(_range: *mut gs_timer_range_t) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_timer_range_get_data(
    _range: *mut gs_timer_range_t,
    _disjoint: *mut bool,
    _frequency: *mut u64,
) -> bool {
    todo!()
}

// --- Shaders -------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_destroy(_shader: *mut gs_shader_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_num_params(_shader: *const gs_shader_t) -> c_int {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_by_idx(
    _shader: *mut gs_shader_t,
    _param: u32,
) -> *mut gs_sparam_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_by_name(
    _shader: *mut gs_shader_t,
    _name: *const c_char,
) -> *mut gs_sparam_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_viewproj_matrix(_shader: *const gs_shader_t) -> *mut gs_sparam_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_world_matrix(_shader: *const gs_shader_t) -> *mut gs_sparam_t {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_get_param_info(
    _param: *const gs_sparam_t,
    _info: *mut gs_shader_param_info,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_bool(_param: *mut gs_sparam_t, _val: bool) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_float(_param: *mut gs_sparam_t, _val: f32) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_int(_param: *mut gs_sparam_t, _val: c_int) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_matrix3(_param: *mut gs_sparam_t, _val: *const matrix3) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_matrix4(_param: *mut gs_sparam_t, _val: *const matrix4) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec2(_param: *mut gs_sparam_t, _val: *const vec2) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec3(_param: *mut gs_sparam_t, _val: *const vec3) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_vec4(_param: *mut gs_sparam_t, _val: *const vec4) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_texture(_param: *mut gs_sparam_t, _val: *mut gs_texture_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_val(_param: *mut gs_sparam_t, _val: *const c_void, _size: usize) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_default(_param: *mut gs_sparam_t) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_shader_set_next_sampler(
    _param: *mut gs_sparam_t,
    _sampler: *mut gs_samplerstate_t,
) {
    todo!()
}

// --- Monitor and debug ------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn device_is_monitor_hdr(_device: *mut gs_device_t, _monitor: *mut c_void) -> bool {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_debug_marker_begin(
    _device: *mut gs_device_t,
    _markername: *const c_char,
    _color: *const f32,
) {
    todo!()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_debug_marker_end(_device: *mut gs_device_t) {
    todo!()
}

// --- Windows-only hard-required entries (graphics-imports-windows.h) ----------------------

// The C backend answers `true` to both (d3d11-subsystem.cpp.hpp lines
// 3076-3084, `device_gdi_texture_available` / `device_shared_texture_available`).

#[unsafe(no_mangle)]
pub extern "C" fn device_gdi_texture_available() -> bool {
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn device_shared_texture_available() -> bool {
    true
}
