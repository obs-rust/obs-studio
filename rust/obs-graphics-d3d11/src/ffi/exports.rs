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
//! The exports delegate to the Windows modules; on non-Windows targets they
//! keep documented defaults so the pure modules and this ABI surface stay
//! checkable. Parameter names mirror the C originals (typos included).

use std::ffi::{c_char, c_int, c_void};

// Graphics lifecycle error codes for all target builds (libobs/graphics/graphics.h).
pub const GS_SUCCESS: c_int = 0;
pub const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `GS_CS_SRGB` of `libobs/graphics/graphics.h`: the identity color space
/// reported when no swap chain is active and by the non-Windows arms.
pub const GS_CS_SRGB: gs_color_space = 0;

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
    gs_duplicator_t,
);

// Pointer-only structs of the required surface: the exports take them by
// pointer and never touch them here, so the real layouts land with the
// slices that implement the paths using them. `gs_init_data` and `vec4`
// are read by the swap-chain slice.

/// `struct gs_window` of `libobs/graphics/graphics.h`: the Windows handle
/// layout (`HWND`) the D3D11 backend reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct gs_window {
    pub hwnd: *mut c_void,
}

/// `struct gs_init_data` of `libobs/graphics/graphics.h`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct gs_init_data {
    pub window: gs_window,
    pub cx: u32,
    pub cy: u32,
    pub num_backbuffers: u32,
    pub format: gs_color_format,
    pub zsformat: gs_zstencil_format,
    pub adapter: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<gs_window>() == 8);
    assert!(std::mem::size_of::<gs_init_data>() == 32);
    assert!(std::mem::offset_of!(gs_init_data, window) == 0);
    assert!(std::mem::offset_of!(gs_init_data, cx) == 8);
    assert!(std::mem::offset_of!(gs_init_data, cy) == 12);
    assert!(std::mem::offset_of!(gs_init_data, num_backbuffers) == 16);
    assert!(std::mem::offset_of!(gs_init_data, format) == 20);
    assert!(std::mem::offset_of!(gs_init_data, zsformat) == 24);
    assert!(std::mem::offset_of!(gs_init_data, adapter) == 28);
};

#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(std::mem::size_of::<gs_window>() == 4);
    assert!(std::mem::size_of::<gs_init_data>() == 28);
    assert!(std::mem::offset_of!(gs_init_data, cx) == 4);
    assert!(std::mem::offset_of!(gs_init_data, adapter) == 24);
};

// The `gs_sampler_info` / `gs_rect` layouts live in `textures_pure` and the
// shader ABI layouts in `shaders_pure` so the exports, the Windows shader
// module and the Tier 1 tests read the same definitions
// (`libobs/graphics/graphics.h:242-263, 309-339`,
// `libobs/graphics/{vec2,vec3,vec4,matrix3,matrix4}.h`).
pub use super::extras_pure::{GS_INVALID_HANDLE, gs_device_loss, gs_monitor_info};
pub use super::shaders_pure::{gs_shader_param_info, matrix3, matrix4, vec2, vec3, vec4};
pub use super::textures_pure::{gs_rect, gs_sampler_info};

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
/// The `enum gs_blend_type` / `enum gs_blend_op_type` aliases and values,
/// the C `gs_vb_data` / `gs_tvertarray` layouts and the blend state, all
/// defined once in `boot_path_pure` so the Tier 1 tests exercise the same
/// code.
pub use crate::boot_path_pure::{
    BlendState, GS_BLEND_DSTALPHA, GS_BLEND_DSTCOLOR, GS_BLEND_INVDSTALPHA, GS_BLEND_INVDSTCOLOR,
    GS_BLEND_INVSRCALPHA, GS_BLEND_INVSRCCOLOR, GS_BLEND_ONE, GS_BLEND_OP_ADD, GS_BLEND_OP_MAX,
    GS_BLEND_OP_MIN, GS_BLEND_OP_REVERSE_SUBTRACT, GS_BLEND_OP_SUBTRACT, GS_BLEND_SRCALPHA,
    GS_BLEND_SRCALPHASAT, GS_BLEND_SRCCOLOR, GS_BLEND_ZERO, gs_blend_op_type, gs_blend_type,
    gs_tvertarray, gs_vb_data,
};

/// `enum gs_depth_test` of `libobs/graphics/graphics.h`.
pub type gs_depth_test = c_int;
/// `enum gs_stencil_side` of `libobs/graphics/graphics.h`.
pub type gs_stencil_side = c_int;
/// `enum gs_stencil_op_type` of `libobs/graphics/graphics.h`.
pub type gs_stencil_op_type = c_int;
/// `enum gs_sample_filter` of `libobs/graphics/graphics.h`.
pub type gs_sample_filter = c_int;
/// `enum gs_address_mode` of `libobs/graphics/graphics.h`.
pub type gs_address_mode = c_int;

/// `enum gs_shader_param_type` of `libobs/graphics/graphics.h`.
pub use super::shaders_pure::gs_shader_param_type;
/// `enum gs_shader_type` of `libobs/graphics/graphics.h`.
pub use super::shaders_pure::gs_shader_type;
/// `GS_SHADER_PARAM_*` values of `libobs/graphics/graphics.h`.
pub use super::shaders_pure::param::{
    BOOL as GS_SHADER_PARAM_BOOL, FLOAT as GS_SHADER_PARAM_FLOAT, INT as GS_SHADER_PARAM_INT,
    INT2 as GS_SHADER_PARAM_INT2, INT3 as GS_SHADER_PARAM_INT3, INT4 as GS_SHADER_PARAM_INT4,
    MATRIX4X4 as GS_SHADER_PARAM_MATRIX4X4, STRING as GS_SHADER_PARAM_STRING,
    TEXTURE as GS_SHADER_PARAM_TEXTURE, UNKNOWN as GS_SHADER_PARAM_UNKNOWN,
    VEC2 as GS_SHADER_PARAM_VEC2, VEC3 as GS_SHADER_PARAM_VEC3, VEC4 as GS_SHADER_PARAM_VEC4,
};
/// `GS_MAX_TEXTURES`, `GS_POINTS`..`GS_TRISTRIP` and
/// `GS_UNSIGNED_SHORT` / `GS_UNSIGNED_LONG` of `libobs/graphics/graphics.h`.
pub use super::shaders_pure::{
    GS_LINES, GS_LINESTRIP, GS_MAX_TEXTURES, GS_POINTS, GS_TRIS, GS_TRISTRIP, GS_UNSIGNED_LONG,
    GS_UNSIGNED_SHORT,
};
/// `GS_SHADER_VERTEX` / `GS_SHADER_PIXEL` of `libobs/graphics/graphics.h`.
pub use super::shaders_pure::{GS_SHADER_PIXEL, GS_SHADER_VERTEX};

/// `GS_DYNAMIC` of `libobs/graphics/graphics.h`: the one buffer flag the
/// D3D11 backend reads (`d3d11-vertexbuffer.cpp.hpp:133`); `GS_DUP_BUFFER`
/// is handled in `obs-graphics` before dispatch.
pub const GS_DYNAMIC: u32 = 1 << 1;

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

/// C's `device_enter_context` (`d3d11-subsystem.cpp.hpp:1593-1597`): does
/// nothing; the D3D11 context is the immediate one.
///
/// # Safety
/// `device` is unchecked; C does nothing with it either way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enter_context(device: *mut gs_device_t) {
    let _ = device;
}

/// C's `device_leave_context` (`d3d11-subsystem.cpp.hpp:1599-1603`): does
/// nothing.
///
/// # Safety
/// `device` is unchecked; C does nothing with it either way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_leave_context(device: *mut gs_device_t) {
    let _ = device;
}

/// C's `device_get_device_obj` (`d3d11-subsystem.cpp.hpp:1605-1608`): the
/// `ID3D11Device*` behind the device, or NULL for a NULL handle.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_device_obj(device: *mut gs_device_t) -> *mut c_void {
    // The C backend builds on Windows only, so elsewhere this module never
    // holds a device: report NULL as for a NULL handle.
    #[cfg(windows)]
    {
        if device.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::state(device).device }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        std::ptr::null_mut()
    }
}

// --- Device resources ------------------------------------------------------

/// `device_swapchain_create` (`d3d11-subsystem.cpp.hpp:1610-1622`):
/// creates and initializes a swap chain; NULL `device`/`data` or any
/// failure returns NULL (failures log the catch string and details).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `data` is NULL or
/// points to a valid `gs_init_data`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_swapchain_create(
    _device: *mut gs_device_t,
    _data: *const gs_init_data,
) -> *mut gs_swapchain_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_swapchain_create(_device, _data) }
    }
    // The C backend builds on Windows only, so elsewhere this module is
    // never the active renderer: report failure.
    #[cfg(not(windows))]
    {
        let _ = (_device, _data);
        std::ptr::null_mut()
    }
}

/// `device_resize` (`d3d11-subsystem.cpp.hpp:1644-1655`): NULL device or
/// no active swap chain logs the no-swap warning; otherwise resizes the
/// active swap chain's buffers and targets (`0` dimensions query the
/// window's client rect).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_resize(_device: *mut gs_device_t, _x: u32, _y: u32) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_resize(_device, _x, _y) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _x, _y);
    }
}

/// `device_get_color_space` (`d3d11-subsystem.cpp.hpp:1657-1660`):
/// returns the current render-target color space (`GS_CS_SRGB` for a
/// NULL device).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_color_space(_device: *mut gs_device_t) -> gs_color_space {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_color_space(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        GS_CS_SRGB
    }
}

/// `device_update_color_space` (`d3d11-subsystem.cpp.hpp:1662-1673`):
/// NULL device or no active swap chain logs the no-swap warning;
/// otherwise resizes when the window's color space differs from the swap
/// chain's.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_update_color_space(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_update_color_space(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

/// `device_get_size` (`d3d11-subsystem.cpp.hpp:1675-1685`): writes the
/// active swap chain's target size, or logs the no-active-swap error once
/// and writes 0 to each non-NULL out pointer.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; each non-NULL out
/// pointer is valid for one `u32` write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_size(_device: *const gs_device_t, _x: *mut u32, _y: *mut u32) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_size(_device, _x, _y) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        if !_x.is_null() {
            // SAFETY: the caller passed a valid out pointer.
            unsafe { *_x = 0 };
        }
        if !_y.is_null() {
            // SAFETY: the caller passed a valid out pointer.
            unsafe { *_y = 0 };
        }
    }
}

/// `device_get_width` (`d3d11-subsystem.cpp.hpp:1687-1695`): the active
/// swap chain's target width, or 0 with the `device_get_size` error.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_width(_device: *const gs_device_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_width(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        0
    }
}

/// `device_get_height` (`d3d11-subsystem.cpp.hpp:1697-1705`): the active
/// swap chain's target height, or 0 with the `device_get_size` error.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_height(_device: *const gs_device_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_height(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        0
    }
}

/// C's `device_texture_create` (`d3d11-subsystem.cpp.hpp:1707-1723`):
/// creates a 2D texture with its views; NULL device returns NULL silently
/// and a creation failure logs the catch string and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or points to one readable level plane per level. When `levels == 0` and
/// `data` is non-NULL the caller must supply
/// `gs_get_total_levels(width, height, 1)` readable level planes (C
/// substitutes the total mip count); otherwise `levels` planes, which must
/// not exceed that total.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: gs_color_format,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::textures::device_texture_create(
                device,
                width,
                height,
                color_format,
                levels,
                data,
                flags,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, width, height, color_format, levels, data, flags);
        std::ptr::null_mut()
    }
}

/// C's `device_cubetexture_create` (`d3d11-subsystem.cpp.hpp:1725-1743`):
/// creates a cube texture (`size` by `size`, six faces) with its views;
/// NULL device returns NULL silently, a creation failure logs the catch
/// string and details and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or points to one readable level plane per face and level. When
/// `levels == 0` and `data` is non-NULL the caller must supply
/// `6 * gs_get_total_levels(size, size, 1)` readable level planes (C
/// substitutes the total mip count); otherwise `6 * levels` planes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_cubetexture_create(
    device: *mut gs_device_t,
    size: u32,
    color_format: gs_color_format,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::textures::device_cubetexture_create(
                device,
                size,
                color_format,
                levels,
                data,
                flags,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, size, color_format, levels, data, flags);
        std::ptr::null_mut()
    }
}

/// C's `device_voltexture_create` (`d3d11-subsystem.cpp.hpp:1745-1760`):
/// creates a volume (3D) texture with its shader resource views; NULL
/// device returns NULL silently, a creation failure logs the catch string
/// and details and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or points to one readable level plane per level. When `levels == 0` and
/// `data` is non-NULL the caller must supply
/// `gs_get_total_levels(width, height, depth)` readable level planes (C
/// substitutes the total mip count); otherwise `levels` planes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_voltexture_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    depth: u32,
    color_format: gs_color_format,
    levels: u32,
    data: *const *const u8,
    flags: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::voltexture::device_voltexture_create(
                device,
                width,
                height,
                depth,
                color_format,
                levels,
                data,
                flags,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (
            device,
            width,
            height,
            depth,
            color_format,
            levels,
            data,
            flags,
        );
        std::ptr::null_mut()
    }
}

/// `device_zstencil_create` (`d3d11-subsystem.cpp.hpp:1762-1774`):
/// creates and initializes a depth-stencil texture and its view; NULL
/// device returns NULL silently, a creation failure logs the catch string
/// and details and returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_zstencil_create(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _format: gs_zstencil_format,
) -> *mut gs_zstencil_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_zstencil_create(_device, _width, _height, _format) }
    }
    // The C backend builds on Windows only, so elsewhere this module is
    // never the active renderer: report failure.
    #[cfg(not(windows))]
    {
        let _ = (_device, _width, _height, _format);
        std::ptr::null_mut()
    }
}

/// C's `device_stagesurface_create`
/// (`d3d11-subsystem.cpp.hpp:1776-1791`): NULL device returns NULL
/// silently; a creation failure logs the catch string and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stagesurface_create(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
    color_format: gs_color_format,
) -> *mut gs_stagesurf_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stagesurface_create(device, width, height, color_format) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, width, height, color_format);
        std::ptr::null_mut()
    }
}

/// C's `device_samplerstate_create`
/// (`d3d11-subsystem.cpp.hpp:1793-1807`): NULL device/info return NULL
/// silently; a creation failure logs the catch string and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `info` is NULL
/// or points to a readable `gs_sampler_info`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_samplerstate_create(
    device: *mut gs_device_t,
    info: *const gs_sampler_info,
) -> *mut gs_samplerstate_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_samplerstate_create(device, info) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, info);
        std::ptr::null_mut()
    }
}

/// C's `device_vertexshader_create`
/// (`d3d11-subsystem.cpp.hpp:1809-1838`): compiles a vertex shader from HLSL,
/// or returns NULL after logging C's error. A compile error stores a
/// `bmalloc`ed copy of the compiler diagnostics in `*error_string` when
/// `error_string` is non-NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `shader` is NULL
/// or a NUL-terminated HLSL source string; `file` is NULL or a NUL-terminated
/// file name used in the log/error text (NULL is logged as `(null)`).
/// `error_string` is NULL or a valid out-param that receives an owned
/// `bmalloc` string only on a compile error and is left untouched otherwise.
/// The returned handle is owned by the caller and freed with
/// `gs_shader_destroy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_vertexshader_create(
    device: *mut gs_device_t,
    shader: *const c_char,
    file: *const c_char,
    error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_vertexshader_create(device, shader, file, error_string) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, shader, file, error_string);
        std::ptr::null_mut()
    }
}

/// C's `device_pixelshader_create`
/// (`d3d11-subsystem.cpp.hpp:1840-1869`): compiles a pixel shader from HLSL,
/// or returns NULL after logging C's error. A compile error stores a
/// `bmalloc`ed copy of the compiler diagnostics in `*error_string` when
/// `error_string` is non-NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `shader` is NULL
/// or a NUL-terminated HLSL source string; `file` is NULL or a NUL-terminated
/// file name used in the log/error text (NULL is logged as `(null)`).
/// `error_string` is NULL or a valid out-param that receives an owned
/// `bmalloc` string only on a compile error and is left untouched otherwise.
/// The returned handle is owned by the caller and freed with
/// `gs_shader_destroy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_pixelshader_create(
    device: *mut gs_device_t,
    shader: *const c_char,
    file: *const c_char,
    error_string: *mut *mut c_char,
) -> *mut gs_shader_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_pixelshader_create(device, shader, file, error_string) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, shader, file, error_string);
        std::ptr::null_mut()
    }
}

/// C's `device_vertexbuffer_create` (`d3d11-subsystem.cpp.hpp:1871-1887`):
/// takes ownership of `data` whether or not creation succeeds and returns
/// the new buffer, or NULL after logging C's error.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is NULL
/// or a `gs_vb_data` allocated with libobs's `bmalloc` (with `bmalloc`-ed
/// arrays) whose ownership this call takes whether or not it succeeds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_vertexbuffer_create(
    device: *mut gs_device_t,
    data: *mut gs_vb_data,
    flags: u32,
) -> *mut gs_vertbuffer_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::create(device, data, flags) }
    }
    // The C backend builds on Windows only, so elsewhere this module is
    // never the active renderer: report failure. `data` is left untouched
    // because libobs's `bfree` is only resolved on Windows.
    #[cfg(not(windows))]
    {
        let _ = (device, data, flags);
        std::ptr::null_mut()
    }
}

/// C's `device_indexbuffer_create` (`d3d11-subsystem.cpp.hpp:1889-1901`):
/// creates the GPU index buffer from the CPU-side `indices`, which transfer
/// to the new buffer; a failed create or a NULL `device` frees `indices`
/// and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `indices` is NULL
/// or a `bmalloc`-allocated array of `num` indices (`2` bytes per element for
/// `GS_UNSIGNED_SHORT`, `4` otherwise) whose ownership transfers to this call
/// whether or not creation succeeds (freed on failure, including a NULL
/// `device`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_indexbuffer_create(
    device: *mut gs_device_t,
    ty: gs_index_type,
    indices: *mut c_void,
    num: usize,
    flags: u32,
) -> *mut gs_indexbuffer_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_indexbuffer_create(device, ty, indices, num, flags) }
    }
    // The C backend builds on Windows only, so elsewhere this module is
    // never the active renderer: report failure. `indices` is left untouched
    // because libobs's `bfree` is only resolved on Windows.
    #[cfg(not(windows))]
    {
        let _ = (device, ty, indices, num, flags);
        std::ptr::null_mut()
    }
}

/// C's `device_timer_create` (`d3d11-subsystem.cpp.hpp:1903-1914`):
/// creates a GPU timer with its two timestamp queries; NULL device returns
/// NULL silently, a creation failure logs the catch string and details and
/// returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_timer_create(device: *mut gs_device_t) -> *mut gs_timer_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::device_timer_create(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        std::ptr::null_mut()
    }
}

/// C's `device_timer_range_create` (`d3d11-subsystem.cpp.hpp:1916-1927`):
/// creates a GPU timer range with its disjointness query; NULL device
/// returns NULL silently, a creation failure logs the catch string and
/// details and returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_timer_range_create(
    device: *mut gs_device_t,
) -> *mut gs_timer_range_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::device_timer_range_create(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        std::ptr::null_mut()
    }
}

// --- Device state ----------------------------------------------------------

/// C's `device_get_texture_type` (`d3d11-subsystem.cpp.hpp:1929-1932`):
/// NULL returns `GS_TEXTURE_2D` (the safe default; C dereferences).
///
/// # Safety
/// `texture` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_texture_type(texture: *const gs_texture_t) -> gs_texture_type {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_get_texture_type(texture) }
    }
    #[cfg(not(windows))]
    {
        let _ = texture;
        super::textures_pure::GS_TEXTURE_2D
    }
}

/// C's `device_load_vertexbuffer` (`d3d11-subsystem.cpp.hpp:1964-1971`):
/// store the current vertex buffer, returning early when it already is the
/// same pointer. No D3D call. NULL `device` is a no-op (C dereferences).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `vertbuffer` is
/// NULL or a live buffer handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_vertexbuffer(
    device: *mut gs_device_t,
    vertbuffer: *mut gs_vertbuffer_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::load(device, vertbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, vertbuffer);
    }
}

/// C's `device_load_indexbuffer` (`d3d11-subsystem.cpp.hpp:1973-2001`):
/// binds `indexbuffer` with `R16_UINT` for 2-byte indices and `R32_UINT`
/// otherwise; NULL unbinds.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `indexbuffer` is
/// NULL or a live handle from `device_indexbuffer_create` that stays valid
/// until unbound or destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_indexbuffer(
    device: *mut gs_device_t,
    indexbuffer: *mut gs_indexbuffer_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_load_indexbuffer(device, indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, indexbuffer);
    }
}

/// C's `device_load_texture` (`d3d11-subsystem.cpp.hpp:2025-2036`):
/// binds the texture's shader view to a pixel-shader unit; NULL texture
/// unbinds it.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `tex` is NULL
/// or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_texture(
    device: *mut gs_device_t,
    tex: *mut gs_texture_t,
    unit: c_int,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_load_texture(device, tex, unit) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, tex, unit);
    }
}

/// C's `device_load_samplerstate`
/// (`d3d11-subsystem.cpp.hpp:2040-2059`): stores the handle and desired
/// sampler for one unit; an unchanged slot returns early.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `samplerstate`
/// is NULL or a live sampler-state handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_samplerstate(
    device: *mut gs_device_t,
    samplerstate: *mut gs_samplerstate_t,
    unit: c_int,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_load_samplerstate(device, samplerstate, unit) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, samplerstate, unit);
    }
}

/// C's `device_load_vertexshader` (`d3d11-subsystem.cpp.hpp:2065-2082`):
/// records the desired vertex shader for `device_draw`; a non-vertex shader
/// is rejected with C's `"Specified shader is not a vertex shader"` log and
/// NULL records "no vertex shader".
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `vertshader` is
/// NULL or a live handle from `device_vertexshader_create` or
/// `device_pixelshader_create` that stays valid until unloaded or destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_vertexshader(
    device: *mut gs_device_t,
    vertshader: *mut gs_shader_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_load_vertexshader(device, vertshader) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, vertshader);
    }
}

/// C's `device_load_pixelshader` (`d3d11-subsystem.cpp.hpp:2098-2131`):
/// records the desired pixel shader and its default sampler states for
/// `device_draw`; a non-pixel shader is rejected with C's `"Specified shader
/// is not a pixel shader"` log and NULL records "no pixel shader".
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `pixelshader` is
/// NULL or a live handle from `device_vertexshader_create` or
/// `device_pixelshader_create` that stays valid until unloaded or destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_pixelshader(
    device: *mut gs_device_t,
    pixelshader: *mut gs_shader_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_load_pixelshader(device, pixelshader) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, pixelshader);
    }
}

/// C's `device_load_default_samplerstate`
/// (`d3d11-subsystem.cpp.hpp:2133-2139`): an oracle TODO no-op.
///
/// # Safety
/// All arguments are unused; no dereference occurs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_default_samplerstate(
    device: *mut gs_device_t,
    b_3d: bool,
    unit: c_int,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_load_default_samplerstate(device, b_3d, unit) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, b_3d, unit);
    }
}

/// C's `device_get_vertex_shader` (`d3d11-subsystem.cpp.hpp:2141-2144`):
/// the handle last recorded by `device_load_vertexshader`, or NULL for a
/// NULL `device` or none.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_vertex_shader(device: *const gs_device_t) -> *mut gs_shader_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_get_vertex_shader(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        std::ptr::null_mut()
    }
}

/// C's `device_get_pixel_shader` (`d3d11-subsystem.cpp.hpp:2146-2149`): the
/// handle last recorded by `device_load_pixelshader`, or NULL for a NULL
/// `device` or none.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_pixel_shader(device: *const gs_device_t) -> *mut gs_shader_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_get_pixel_shader(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        std::ptr::null_mut()
    }
}

/// `device_get_render_target` (`d3d11-subsystem.cpp.hpp:2151-2158`):
/// returns the bound render target, hiding the active swap chain's
/// embedded target; NULL device returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_render_target(
    _device: *const gs_device_t,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_render_target(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        std::ptr::null_mut()
    }
}

/// `device_get_zstencil_target` (`d3d11-subsystem.cpp.hpp:2160-2167`):
/// returns the bound depth-stencil target, hiding the active swap chain's
/// embedded one; NULL device returns NULL.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_zstencil_target(
    _device: *const gs_device_t,
) -> *mut gs_zstencil_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_get_zstencil_target(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        std::ptr::null_mut()
    }
}

/// `device_set_render_target` (`d3d11-subsystem.cpp.hpp:2200-2203`):
/// binds a render target and depth-stencil with `GS_CS_SRGB`; NULL
/// `tex`/`zstencil` resolve to the active swap chain's embedded objects.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex` and
/// `zstencil` are NULL, the active swap chain's embedded objects, or live
/// handles from this backend.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_render_target(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_set_render_target(_device, _tex, _zstencil) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _tex, _zstencil);
    }
}

/// `device_set_render_target_with_color_space`
/// (`d3d11-subsystem.cpp.hpp:2205-2209`): binds a render target and
/// depth-stencil with an explicit color space.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `tex` and
/// `zstencil` are NULL, the active swap chain's embedded objects, or live
/// handles from this backend.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_render_target_with_color_space(
    _device: *mut gs_device_t,
    _tex: *mut gs_texture_t,
    _zstencil: *mut gs_zstencil_t,
    _space: gs_color_space,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::swapchain::device_set_render_target_with_color_space(
                _device, _tex, _zstencil, _space,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _tex, _zstencil, _space);
    }
}

/// C's `device_set_cube_render_target` (`d3d11-subsystem.cpp.hpp:2211-2243`):
/// binds a cube face (`side` 0..6) as the render target; a NULL `device`
/// is a no-op, a non-cube texture logs the not-a-cube error and leaves the
/// target unchanged, and a NULL cube texture unbinds (or substitutes the
/// active swap chain's target and depth-stencil).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `cubetex` is
/// NULL or a live texture handle; `zstencil` is NULL or a live handle from
/// `device_zstencil_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_cube_render_target(
    device: *mut gs_device_t,
    cubetex: *mut gs_texture_t,
    side: c_int,
    zstencil: *mut gs_zstencil_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_set_cube_render_target(device, cubetex, side, zstencil) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, cubetex, side, zstencil);
    }
}

/// `device_enable_framebuffer_srgb`
/// (`d3d11-subsystem.cpp.hpp:2245-2251`): enables or disables sRGB
/// render-target views, invalidating the framebuffer on a change.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_framebuffer_srgb(_device: *mut gs_device_t, _enable: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_enable_framebuffer_srgb(_device, _enable) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _enable);
    }
}

/// `device_framebuffer_srgb_enabled`
/// (`d3d11-subsystem.cpp.hpp:2253-2256`): whether sRGB render-target
/// views are enabled; NULL device returns false.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_framebuffer_srgb_enabled(_device: *mut gs_device_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_framebuffer_srgb_enabled(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        false
    }
}

// --- Device draw and present ------------------------------------------------

/// C's `device_copy_texture` (`d3d11-subsystem.cpp.hpp:2354-2357`):
/// forwards as a whole-resource copy.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `dst` and
/// `src` are NULL or live texture handles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_copy_texture(
    device: *mut gs_device_t,
    dst: *mut gs_texture_t,
    src: *mut gs_texture_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_copy_texture(device, dst, src) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, dst, src);
    }
}

/// C's `device_copy_texture_region`
/// (`d3d11-subsystem.cpp.hpp:2307-2352`): validates the region and copies
/// it, logging validation failures; NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `dst` and
/// `src` are NULL or live texture handles.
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
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::textures::device_copy_texture_region(
                device, dst, dst_x, dst_y, src, src_x, src_y, src_w, src_h,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, dst, dst_x, dst_y, src, src_x, src_y, src_w, src_h);
    }
}

/// C's `device_stage_texture` (`d3d11-subsystem.cpp.hpp:2359-2386`):
/// copies a whole texture into a staging surface, logging validation
/// failures; NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `dst` is NULL
/// or a live stage-surface handle; `src` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stage_texture(
    device: *mut gs_device_t,
    dst: *mut gs_stagesurf_t,
    src: *mut gs_texture_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stage_texture(device, dst, src) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, dst, src);
    }
}

/// `device_begin_frame` (`d3d11-subsystem.cpp.hpp:2390-2396`): no-op in
/// D3D11 (C additionally resets deferred duplicators).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_begin_frame(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_begin_frame(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

/// `device_begin_scene` (`d3d11-subsystem.cpp.hpp:2398-2401`): clears
/// every tracked pixel-shader resource slot (`clear_textures`).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_begin_scene(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_begin_scene(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

/// C's `device_draw` (`d3d11-subsystem.cpp.hpp:2403-2467`): validates the
/// required shader/buffer/target state (logging C's exact `"No ..."`
/// messages), flushes and uploads shaders, vertex buffers, samplers and
/// render state, updates the primitive topology and issues `DrawIndexed`
/// (when an index buffer is bound) or `Draw`. `num_verts == 0` uses the
/// bound index/vertex buffer's count.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; the currently
/// loaded vertex/pixel shaders, vertex buffers, index buffer and render
/// target or swap chain must be live handles bound through the matching
/// `device_load_*` / setter exports.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_draw(
    device: *mut gs_device_t,
    draw_mode: gs_draw_mode,
    start_vert: u32,
    num_verts: u32,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::device_draw(device, draw_mode, start_vert, num_verts) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, draw_mode, start_vert, num_verts);
    }
}

/// `device_end_scene` (`d3d11-subsystem.cpp.hpp:2469-2473`): no-op.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_end_scene(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_end_scene(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

/// `device_load_swapchain` (`d3d11-subsystem.cpp.hpp:2475-2498`):
/// activates `_swaphchain` (or deactivates for NULL) and rebinds the
/// render target through `device_set_render_target_internal`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `_swaphchain` is
/// NULL or a live handle from `device_swapchain_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_load_swapchain(
    _device: *mut gs_device_t,
    _swaphchain: *mut gs_swapchain_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_load_swapchain(_device, _swaphchain) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _swaphchain);
    }
}

/// `device_clear` (`d3d11-subsystem.cpp.hpp:2500-2525`): clears the
/// bound target's render-target view (`GS_CLEAR_COLOR`, using `_color`)
/// and/or depth-stencil view (`GS_CLEAR_DEPTH` / `GS_CLEAR_STENCIL`).
/// NULL color or view skips that clear independently.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `_color` is NULL
/// or points to a valid `vec4`; any bound target is from this backend.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_clear(
    _device: *mut gs_device_t,
    _clear_flags: u32,
    _color: *const vec4,
    _depth: f32,
    _stencil: u8,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_clear(_device, _clear_flags, _color, _depth, _stencil) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _clear_flags, _color, _depth, _stencil);
    }
}

/// `device_is_present_ready` (`d3d11-subsystem.cpp.hpp:2527-2539`):
/// whether the active swap chain can present (`false` with a logged
/// warning when there is no active swap chain).
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_is_present_ready(_device: *mut gs_device_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_is_present_ready(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
        false
    }
}

/// `device_present` (`d3d11-subsystem.cpp.hpp:2541-2557`): unbinds OM
/// render targets, invalidates the framebuffer and presents the active
/// swap chain; no active swap chain logs the no-swap warning.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_present(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_present(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

/// `device_flush` (`d3d11-subsystem.cpp.hpp:2559-2562`):
/// `context->Flush()`.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_flush(_device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_flush(_device) }
    }
    #[cfg(not(windows))]
    {
        let _ = _device;
    }
}

// --- Device raster and blend state ------------------------------------------

/// C's `device_set_cull_mode` (`d3d11-subsystem.cpp.hpp:2564-2572`):
/// stores the cull mode and flags the raster state changed.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_cull_mode(device: *mut gs_device_t, mode: gs_cull_mode) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_set_cull_mode(device, mode) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, mode);
    }
}

/// C's `device_get_cull_mode` (`d3d11-subsystem.cpp.hpp:2574-2577`):
/// NULL device returns `GS_BACK`.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_cull_mode(device: *const gs_device_t) -> gs_cull_mode {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_get_cull_mode(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        super::textures_pure::GS_BACK
    }
}

/// C's `device_enable_blending` (`d3d11-subsystem.cpp.hpp:2579-2587`).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_blending(device: *mut gs_device_t, enable: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_enable_blending(device, enable) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, enable);
    }
}

/// C's `device_enable_depth_test` (`d3d11-subsystem.cpp.hpp:2589-2597`).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_depth_test(device: *mut gs_device_t, enable: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_enable_depth_test(device, enable) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, enable);
    }
}

/// C's `device_enable_stencil_test`
/// (`d3d11-subsystem.cpp.hpp:2599-2607`).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_stencil_test(device: *mut gs_device_t, enable: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_enable_stencil_test(device, enable) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, enable);
    }
}

/// C's `device_enable_stencil_write`
/// (`d3d11-subsystem.cpp.hpp:2609-2617`).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_stencil_write(device: *mut gs_device_t, enable: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_enable_stencil_write(device, enable) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, enable);
    }
}

/// C's `device_enable_color` (`d3d11-subsystem.cpp.hpp:2619-2631`):
/// stores the four color-mask enables and flags the blend state changed.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_enable_color(
    device: *mut gs_device_t,
    red: bool,
    green: bool,
    blue: bool,
    alpha: bool,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_enable_color(device, red, green, blue, alpha) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, red, green, blue, alpha);
    }
}

/// C's `device_blend_function` (`d3d11-subsystem.cpp.hpp:2633-2645`):
/// stores a combined color/alpha factor pair and flags the state changed
/// unless all four factors already match.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_blend_function(
    device: *mut gs_device_t,
    src: gs_blend_type,
    dest: gs_blend_type,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::blend::set_function(device, src, dest) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, src, dest);
    }
}

/// C's `device_blend_function_separate`
/// (`d3d11-subsystem.cpp.hpp:2647-2660`): stores separate color and alpha
/// factor pairs and flags the state changed unless all four already match.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_blend_function_separate(
    device: *mut gs_device_t,
    src_c: gs_blend_type,
    dest_c: gs_blend_type,
    src_a: gs_blend_type,
    dest_a: gs_blend_type,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::blend::set_function_separate(device, src_c, dest_c, src_a, dest_a) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, src_c, dest_c, src_a, dest_a);
    }
}

/// C's `device_blend_op` (`d3d11-subsystem.cpp.hpp:2662-2670`): stores the
/// blend operation and flags the state changed unless it already matches.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_blend_op(device: *mut gs_device_t, op: gs_blend_op_type) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::blend::set_op(device, op) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, op);
    }
}

/// C's `device_depth_function` (`d3d11-subsystem.cpp.hpp:2672-2680`):
/// updates the depth comparison and flags the state changed.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_depth_function(device: *mut gs_device_t, test: gs_depth_test) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_depth_function(device, test) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, test);
    }
}

/// C's `device_stencil_function` (`d3d11-subsystem.cpp.hpp:2692-2702`):
/// updates the selected front/back stencil test.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stencil_function(
    device: *mut gs_device_t,
    side: gs_stencil_side,
    test: gs_depth_test,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stencil_function(device, side, test) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, side, test);
    }
}

/// C's `device_stencil_op` (`d3d11-subsystem.cpp.hpp:2717-2728`): updates
/// the front/back stencil operations and flags the state changed.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stencil_op(
    device: *mut gs_device_t,
    side: gs_stencil_side,
    fail: gs_stencil_op_type,
    zfail: gs_stencil_op_type,
    zpass: gs_stencil_op_type,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stencil_op(device, side, fail, zfail, zpass) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, side, fail, zfail, zpass);
    }
}

// --- Device view ------------------------------------------------------------

/// C's `device_set_viewport` (`d3d11-subsystem.cpp.hpp:2730-2750`):
/// issues `RSSetViewports` and stores the rectangle for the getter.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_viewport(
    device: *mut gs_device_t,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_set_viewport(device, x, y, width, height) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, x, y, width, height);
    }
}

/// C's `device_get_viewport` (`d3d11-subsystem.cpp.hpp:2752-2755`):
/// NULL device/output leaves the output untouched.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `rect` is NULL
/// or a valid out pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_viewport(device: *const gs_device_t, rect: *mut gs_rect) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_get_viewport(device, rect) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        if !rect.is_null() {
            // SAFETY: the caller guarantees `rect` is a valid out pointer.
            unsafe { *rect = super::textures_pure::gs_rect::default() };
        }
    }
}

/// C's `device_set_scissor_rect` (`d3d11-subsystem.cpp.hpp:2757-2767`):
/// stores scissor enablement, issues `RSSetScissorRects` for a non-NULL
/// rectangle and flags the raster state changed unconditionally.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `rect` is NULL
/// or points to a readable `gs_rect`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_set_scissor_rect(device: *mut gs_device_t, rect: *const gs_rect) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_set_scissor_rect(device, rect) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, rect);
    }
}

/// C's `device_ortho` (`d3d11-subsystem.cpp.hpp:2769-2792`): computes
/// the orthographic projection matrix (parameters in the C order: top
/// before bottom).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_ortho(
    device: *mut gs_device_t,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_ortho(device, left, right, top, bottom, znear, zfar) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, left, right, top, bottom, znear, zfar);
    }
}

/// C's `device_frustum` (`d3d11-subsystem.cpp.hpp:2794-2818`): computes
/// the perspective projection matrix (parameters in the C order: top
/// before bottom).
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_frustum(
    device: *mut gs_device_t,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    znear: f32,
    zfar: f32,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_frustum(device, left, right, top, bottom, znear, zfar) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, left, right, top, bottom, znear, zfar);
    }
}

/// C's `device_projection_push` (`d3d11-subsystem.cpp.hpp:2820-2825`):
/// pushes the current projection matrix.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_projection_push(device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_projection_push(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
    }
}

/// C's `device_projection_pop` (`d3d11-subsystem.cpp.hpp:2827-2836`):
/// restores the last pushed matrix; an empty stack is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_projection_pop(device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_projection_pop(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
    }
}

// --- Swapchain ---------------------------------------------------------------

/// `gs_swapchain_destroy` (`d3d11-subsystem.cpp.hpp:2838-2852`): unbinds
/// the embedded target, deactivates the swap chain if active, releases
/// its references and frees it; NULL is a no-op.
///
/// # Safety
/// `_swapchain` is NULL or a live handle from `device_swapchain_create`
/// that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_swapchain_destroy(_swapchain: *mut gs_swapchain_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::gs_swapchain_destroy(_swapchain) }
    }
    #[cfg(not(windows))]
    {
        let _ = _swapchain;
    }
}

// --- Textures ------------------------------------------------------------------

/// C's `gs_texture_destroy` (`d3d11-subsystem.cpp.hpp:2854-2860`): unbinds
/// the texture, unregisters it and frees it; NULL is a no-op.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create` that has
/// not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_destroy(tex: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_destroy(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
    }
}

/// C's `gs_texture_get_width` (`d3d11-subsystem.cpp.hpp:2862-2869`): 0
/// for NULL/non-2D handles.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_width(tex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_get_width(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        0
    }
}

/// C's `gs_texture_get_height` (`d3d11-subsystem.cpp.hpp:2871-2878`): 0
/// for NULL/non-2D handles.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_height(tex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_get_height(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        0
    }
}

/// C's `gs_texture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2880-2887`): `GS_UNKNOWN` for NULL/non-2D.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_color_format(tex: *const gs_texture_t) -> gs_color_format {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_get_color_format(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        super::textures_pure::GS_UNKNOWN
    }
}

/// C's `gs_texture_map` (`d3d11-subsystem.cpp.hpp:2889-2906`): maps
/// subresource 0 for upload and writes the out-parameters only on
/// success. NULL handles/out-pointers leave them untouched.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`; `ptr` and
/// `linesize` are NULL or valid out pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_map(
    tex: *mut gs_texture_t,
    ptr: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_map(tex, ptr, linesize) }
    }
    #[cfg(not(windows))]
    {
        let _ = (tex, ptr, linesize);
        false
    }
}

/// C's `gs_texture_unmap` (`d3d11-subsystem.cpp.hpp:2908-2914`): NULL and
/// non-2D handles are no-ops.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_unmap(tex: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_unmap(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
    }
}

/// C's `gs_texture_get_obj` (`d3d11-subsystem.cpp.hpp:2916-2927`): the
/// underlying resource, or NULL for NULL/non-2D handles.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_obj(tex: *const gs_texture_t) -> *mut c_void {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_get_obj(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        std::ptr::null_mut()
    }
}

/// C's `gs_cubetexture_destroy` (`d3d11-subsystem.cpp.hpp:2930-2936`):
/// unbinds the cube texture if it is the current render target, releases
/// its COM objects and frees the handle; NULL is a no-op.
///
/// # Safety
/// `cubetex` is NULL or a live handle from `device_cubetexture_create` that
/// has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_destroy(cubetex: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_cubetexture_destroy(cubetex) }
    }
    #[cfg(not(windows))]
    {
        let _ = cubetex;
    }
}

/// C's `gs_cubetexture_get_size` (`d3d11-subsystem.cpp.hpp:2938-2946`): the
/// face side length for a cube texture, or `0` for NULL and non-cube
/// handles.
///
/// # Safety
/// `cubetex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_get_size(cubetex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_cubetexture_get_size(cubetex) }
    }
    #[cfg(not(windows))]
    {
        let _ = cubetex;
        0
    }
}

/// C's `gs_cubetexture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2948-2956`): the color format for a cube
/// texture, or `GS_UNKNOWN` for NULL and non-cube handles.
///
/// # Safety
/// `cubetex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_cubetexture_get_color_format(
    cubetex: *const gs_texture_t,
) -> gs_color_format {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_cubetexture_get_color_format(cubetex) }
    }
    #[cfg(not(windows))]
    {
        let _ = cubetex;
        super::textures_pure::GS_UNKNOWN
    }
}

/// C's `gs_voltexture_destroy` (`d3d11-subsystem.cpp.hpp:2958-2964`):
/// unbinds the volume texture if it is the current render target, releases
/// its COM objects and frees the handle; NULL is a no-op.
///
/// # Safety
/// `voltex` is NULL or a live handle from `device_voltexture_create` that
/// has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_destroy(voltex: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::voltexture::destroy(voltex) }
    }
    #[cfg(not(windows))]
    {
        let _ = voltex;
    }
}

/// C's `gs_voltexture_get_width` (`d3d11-subsystem.cpp.hpp:2966-2972`):
/// the stored width for a live 3D texture (deliberate divergence: the
/// oracle stub returns `0`), or `0` for NULL and non-3D handles.
///
/// # Safety
/// `voltex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_get_width(voltex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::voltexture::gs_voltexture_get_width(voltex) }
    }
    #[cfg(not(windows))]
    {
        let _ = voltex;
        0
    }
}

/// C's `gs_voltexture_get_height` (`d3d11-subsystem.cpp.hpp:2973-2979`):
/// the stored height for a live 3D texture (deliberate divergence: the
/// oracle stub returns `0`), or `0` for NULL and non-3D handles.
///
/// # Safety
/// `voltex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_get_height(voltex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::voltexture::gs_voltexture_get_height(voltex) }
    }
    #[cfg(not(windows))]
    {
        let _ = voltex;
        0
    }
}

/// C's `gs_voltexture_get_depth` (`d3d11-subsystem.cpp.hpp:2980-2986`): the
/// stored depth for a live 3D texture (deliberate divergence: the oracle
/// stub returns `0`), or `0` for NULL and non-3D handles.
///
/// # Safety
/// `voltex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_get_depth(voltex: *const gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::voltexture::gs_voltexture_get_depth(voltex) }
    }
    #[cfg(not(windows))]
    {
        let _ = voltex;
        0
    }
}

/// C's `gs_voltexture_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:2987-2993`): the stored color format for a
/// live 3D texture (deliberate divergence: the oracle stub returns
/// `GS_UNKNOWN`), or `GS_UNKNOWN` for NULL and non-3D handles.
///
/// # Safety
/// `voltex` is NULL or a live texture handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_voltexture_get_color_format(
    voltex: *const gs_texture_t,
) -> gs_color_format {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::voltexture::gs_voltexture_get_color_format(voltex) }
    }
    #[cfg(not(windows))]
    {
        let _ = voltex;
        super::textures_pure::GS_UNKNOWN
    }
}

/// C's `gs_stagesurface_destroy` (`d3d11-subsystem.cpp.hpp:2994-2997`):
/// releases the staging texture and frees the object; NULL is a no-op.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`
/// that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_destroy(stagesurf: *mut gs_stagesurf_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_destroy(stagesurf) }
    }
    #[cfg(not(windows))]
    {
        let _ = stagesurf;
    }
}

/// C's `gs_stagesurface_get_width`
/// (`d3d11-subsystem.cpp.hpp:2999-3002`): 0 for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_width(stagesurf: *const gs_stagesurf_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_get_width(stagesurf) }
    }
    #[cfg(not(windows))]
    {
        let _ = stagesurf;
        0
    }
}

/// C's `gs_stagesurface_get_height`
/// (`d3d11-subsystem.cpp.hpp:3004-3007`): 0 for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_height(stagesurf: *const gs_stagesurf_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_get_height(stagesurf) }
    }
    #[cfg(not(windows))]
    {
        let _ = stagesurf;
        0
    }
}

/// C's `gs_stagesurface_get_color_format`
/// (`d3d11-subsystem.cpp.hpp:3009-3012`): `GS_UNKNOWN` for NULL.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_get_color_format(
    stagesurf: *const gs_stagesurf_t,
) -> gs_color_format {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_get_color_format(stagesurf) }
    }
    #[cfg(not(windows))]
    {
        let _ = stagesurf;
        super::textures_pure::GS_UNKNOWN
    }
}

/// C's `gs_stagesurface_map` (`d3d11-subsystem.cpp.hpp:3014-3025`): maps
/// subresource 0 for reading and writes the out-parameters only on
/// success. NULL handles/out-pointers leave them untouched.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`;
/// `data` and `linesize` are NULL or valid out pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_map(
    stagesurf: *mut gs_stagesurf_t,
    data: *mut *mut u8,
    linesize: *mut u32,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_map(stagesurf, data, linesize) }
    }
    #[cfg(not(windows))]
    {
        let _ = (stagesurf, data, linesize);
        false
    }
}

/// C's `gs_stagesurface_unmap` (`d3d11-subsystem.cpp.hpp:3046-3049`):
/// unmaps subresource 0; NULL is a no-op.
///
/// # Safety
/// `stagesurf` is NULL or a live handle from `device_stagesurface_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_stagesurface_unmap(stagesurf: *mut gs_stagesurf_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_stagesurface_unmap(stagesurf) }
    }
    #[cfg(not(windows))]
    {
        let _ = stagesurf;
    }
}

// --- Zstencil and sampler states ------------------------------------------------

/// `gs_zstencil_destroy` (`d3d11-subsystem.cpp.hpp:3068-3071`): unbinds
/// the depth-stencil from its device if bound, releases its view and
/// texture and frees it; NULL is a no-op.
///
/// # Safety
/// `_zstencil` is NULL or a live handle from `device_zstencil_create`
/// that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_zstencil_destroy(_zstencil: *mut gs_zstencil_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::gs_zstencil_destroy(_zstencil) }
    }
    #[cfg(not(windows))]
    {
        let _ = _zstencil;
    }
}

/// C's `gs_samplerstate_destroy` (`d3d11-subsystem.cpp.hpp:3073-3093`):
/// clears sampler slots, invalidates the sampler in the pipeline tracker
/// and frees the object; NULL is a no-op.
///
/// # Safety
/// `samplerstate` is NULL or a live handle from
/// `device_samplerstate_create` that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_samplerstate_destroy(samplerstate: *mut gs_samplerstate_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_samplerstate_destroy(samplerstate) }
    }
    #[cfg(not(windows))]
    {
        let _ = samplerstate;
    }
}

// --- Vertex and index buffers ----------------------------------------------------

/// C's `gs_vertexbuffer_destroy` (`d3d11-subsystem.cpp.hpp:3095-3101`):
/// clears `last_vertex_buffer` when it is this buffer, releases the D3D11
/// buffers and frees the owned data. NULL is a no-op, as C's `delete
/// nullptr`.
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `device_vertexbuffer_create`
/// not yet destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_destroy(vertbuffer: *mut gs_vertbuffer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::destroy(vertbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = vertbuffer;
    }
}

/// C's `gs_vertexbuffer_flush` (`d3d11-subsystem.cpp.hpp:3135-3138`):
/// re-upload the buffer's own vertex arrays. Non-dynamic buffers log and
/// return unchanged; NULL is a no-op (C dereferences).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `device_vertexbuffer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_flush(vertbuffer: *mut gs_vertbuffer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::flush(vertbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = vertbuffer;
    }
}

/// C's `gs_vertexbuffer_flush_direct`
/// (`d3d11-subsystem.cpp.hpp:3140-3143`): re-upload the given vertex arrays.
/// NULL `vertbuffer` or `data` is a no-op (C dereferences both).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `device_vertexbuffer_create`;
/// `data` is NULL or a `gs_vb_data` whose arrays hold `num` vertices for
/// this buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_flush_direct(
    vertbuffer: *mut gs_vertbuffer_t,
    data: *const gs_vb_data,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::flush_direct(vertbuffer, data) }
    }
    #[cfg(not(windows))]
    {
        let _ = (vertbuffer, data);
    }
}

/// C's `gs_vertexbuffer_get_data` (`d3d11-subsystem.cpp.hpp:3145-3148`):
/// the buffer's owned `gs_vb_data`, or NULL for a NULL handle (C
/// dereferences it).
///
/// # Safety
/// `vertbuffer` is NULL or a live handle from `device_vertexbuffer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_vertexbuffer_get_data(
    vertbuffer: *const gs_vertbuffer_t,
) -> *mut gs_vb_data {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::vertexbuffer::get_data(vertbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = vertbuffer;
        std::ptr::null_mut()
    }
}

/// `gs_indexbuffer_destroy` (`d3d11-subsystem.cpp.hpp:3150-3153`, which is
/// only `delete indexbuffer`): releases the COM buffer and CPU-side
/// `indices`; NULL is a no-op. Unlike the oracle, this port also clears the
/// device's current index buffer when it is this one: a contract-mandated
/// safe deviation (issue #7429) that avoids a dangling pointer in the next
/// `device_draw`.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`
/// that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_destroy(indexbuffer: *mut gs_indexbuffer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_destroy(indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = indexbuffer;
    }
}

/// C's `gs_indexbuffer_flush` (`d3d11-subsystem.cpp.hpp:3174-3177`):
/// uploads the CPU-side `indices` to a dynamic buffer through
/// `gs_indexbuffer_flush_internal`; non-dynamic buffers are a no-op.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`;
/// its CPU-side `indices` array is readable for `num * index_size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_flush(indexbuffer: *mut gs_indexbuffer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_flush(indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = indexbuffer;
    }
}

/// C's `gs_indexbuffer_flush_direct` (`d3d11-subsystem.cpp.hpp:3179-3182`,
/// via `gs_indexbuffer_flush_internal`): uploads `data` to a dynamic buffer;
/// non-dynamic buffers, a NULL `data` on a non-empty buffer and map failures
/// are no-ops.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`;
/// `data` is NULL or readable for `num * index_size` bytes (filtered by the
/// index type and buffer kind).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_flush_direct(
    indexbuffer: *mut gs_indexbuffer_t,
    data: *const c_void,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_flush_direct(indexbuffer, data) }
    }
    #[cfg(not(windows))]
    {
        let _ = (indexbuffer, data);
    }
}

/// C's `gs_indexbuffer_get_data` (`d3d11-subsystem.cpp.hpp:3184-3187`): the
/// owned CPU-side index array, or NULL for a NULL `indexbuffer`.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_data(
    indexbuffer: *const gs_indexbuffer_t,
) -> *mut c_void {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_get_data(indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = indexbuffer;
        std::ptr::null_mut()
    }
}

/// C's `gs_indexbuffer_get_num_indices` (`d3d11-subsystem.cpp.hpp:3189-3192`):
/// the number of indices, or 0 for a NULL `indexbuffer`.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_num_indices(
    indexbuffer: *const gs_indexbuffer_t,
) -> usize {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_get_num_indices(indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = indexbuffer;
        0
    }
}

/// C's `gs_indexbuffer_get_type` (`d3d11-subsystem.cpp.hpp:3194-3197`): the
/// element type, or `GS_UNSIGNED_SHORT` for a NULL `indexbuffer`.
///
/// # Safety
/// `indexbuffer` is NULL or a live handle from `device_indexbuffer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_indexbuffer_get_type(
    indexbuffer: *const gs_indexbuffer_t,
) -> gs_index_type {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_indexbuffer_get_type(indexbuffer) }
    }
    #[cfg(not(windows))]
    {
        let _ = indexbuffer;
        GS_UNSIGNED_SHORT
    }
}

// --- Timers ------------------------------------------------------------------------

/// C's `gs_timer_destroy` (`d3d11-subsystem.cpp.hpp:3199-3202`): unregisters
/// the timer, releases its queries and frees the handle; NULL is a no-op.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create` that has not
/// been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_destroy(timer: *mut gs_timer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_destroy(timer) }
    }
    #[cfg(not(windows))]
    {
        let _ = timer;
    }
}

/// C's `gs_timer_begin` (`d3d11-subsystem.cpp.hpp:3204-3207`): records the
/// begin timestamp by ending `query_begin`; NULL is a no-op. The HRESULT is
/// ignored.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_begin(timer: *mut gs_timer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_begin(timer) }
    }
    #[cfg(not(windows))]
    {
        let _ = timer;
    }
}

/// C's `gs_timer_end` (`d3d11-subsystem.cpp.hpp:3209-3212`): records the
/// end timestamp by ending `query_end`; NULL is a no-op. The HRESULT is
/// ignored.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_end(timer: *mut gs_timer_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_end(timer) }
    }
    #[cfg(not(windows))]
    {
        let _ = timer;
    }
}

/// C's `gs_timer_get_data` (`d3d11-subsystem.cpp.hpp:3214-3227`): reads the
/// elapsed ticks with two non-blocking `GetData` calls; `false` (with
/// `ticks` untouched) when the timer or `ticks` is NULL or either query is
/// not ready.
///
/// # Safety
/// `timer` is NULL or a live handle from `device_timer_create`; `ticks` is
/// NULL or a valid out pointer for one `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_get_data(timer: *mut gs_timer_t, ticks: *mut u64) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_get_data(timer, ticks) }
    }
    #[cfg(not(windows))]
    {
        let _ = (timer, ticks);
        false
    }
}

/// C's `gs_timer_range_destroy` (`d3d11-subsystem.cpp.hpp:3229-3232`):
/// unregisters the timer range, releases its query and frees the handle;
/// NULL is a no-op.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create` that
/// has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_destroy(range: *mut gs_timer_range_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_range_destroy(range) }
    }
    #[cfg(not(windows))]
    {
        let _ = range;
    }
}

/// C's `gs_timer_range_begin` (`d3d11-subsystem.cpp.hpp:3234-3237`): begins
/// the disjointness query; returns `true` on success (the C++ method is
/// `void`, the slot returns `bool`) and `false` for NULL.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_begin(range: *mut gs_timer_range_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_range_begin(range) }
    }
    #[cfg(not(windows))]
    {
        let _ = range;
        false
    }
}

/// C's `gs_timer_range_end` (`d3d11-subsystem.cpp.hpp:3239-3242`): ends the
/// disjointness query; returns `true` on success and `false` for NULL.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_end(range: *mut gs_timer_range_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_range_end(range) }
    }
    #[cfg(not(windows))]
    {
        let _ = range;
        false
    }
}

/// C's `gs_timer_range_get_data` (`d3d11-subsystem.cpp.hpp:3244-3252`):
/// reads the disjointness flag and frequency with one non-blocking
/// `GetData`; `false` (outputs untouched) when the range, `disjoint` or
/// `frequency` is NULL or the query is not ready.
///
/// # Safety
/// `range` is NULL or a live handle from `device_timer_range_create`;
/// `disjoint` and `frequency` are NULL or valid out pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_timer_range_get_data(
    range: *mut gs_timer_range_t,
    disjoint: *mut bool,
    frequency: *mut u64,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::timers::gs_timer_range_get_data(range, disjoint, frequency) }
    }
    #[cfg(not(windows))]
    {
        let _ = (range, disjoint, frequency);
        false
    }
}

// --- Shaders -------------------------------------------------------------------------

/// C's `gs_shader_destroy` (`d3d11-shader.cpp.hpp:415-461`): unbinds the
/// shader from the device and pipeline state, clears matching cached sampler
/// slots, releases its COM objects and frees the handle; NULL is a no-op.
///
/// # Safety
/// `shader` is NULL or a live handle from `device_vertexshader_create` or
/// `device_pixelshader_create` that has not been destroyed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_destroy(shader: *mut gs_shader_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_destroy(shader) }
    }
    #[cfg(not(windows))]
    {
        let _ = shader;
    }
}

/// C's `gs_shader_get_num_params` (`d3d11-shader.cpp.hpp:463-466`): the
/// number of parameters, or 0 for a NULL `shader`.
///
/// # Safety
/// `shader` is NULL or a live handle from `device_vertexshader_create` or
/// `device_pixelshader_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_num_params(shader: *const gs_shader_t) -> c_int {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_num_params(shader) }
    }
    #[cfg(not(windows))]
    {
        let _ = shader;
        0
    }
}

/// C's `gs_shader_get_param_by_idx` (`d3d11-shader.cpp.hpp:468-471`): the
/// parameter at `param`, or NULL when `shader` is NULL or `param` is out of
/// range.
///
/// # Safety
/// `shader` is NULL or a live shader handle; the returned parameter pointer
/// borrows the shader's parameter storage and is valid only while `shader`
/// stays alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_param_by_idx(
    shader: *mut gs_shader_t,
    param: u32,
) -> *mut gs_sparam_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_param_by_idx(shader, param) }
    }
    #[cfg(not(windows))]
    {
        let _ = (shader, param);
        std::ptr::null_mut()
    }
}

/// C's `gs_shader_get_param_by_name` (`d3d11-shader.cpp.hpp:473-483`): the
/// first parameter whose name matches `name` byte for byte, or NULL when
/// `shader` or `name` is NULL or no parameter matches.
///
/// # Safety
/// `shader` is NULL or a live shader handle; `name` is NULL or a valid
/// NUL-terminated C string. The returned pointer borrows the shader's
/// parameter storage and is valid only while `shader` stays alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_param_by_name(
    shader: *mut gs_shader_t,
    name: *const c_char,
) -> *mut gs_sparam_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_param_by_name(shader, name) }
    }
    #[cfg(not(windows))]
    {
        let _ = (shader, name);
        std::ptr::null_mut()
    }
}

/// C's `gs_shader_get_viewproj_matrix` (`d3d11-shader.cpp.hpp:485-492`): a
/// vertex shader's `"ViewProj"` parameter, or NULL for a NULL or pixel
/// shader or when the shader has no such uniform.
///
/// # Safety
/// `shader` is NULL or a live shader handle; the returned pointer borrows
/// the shader's parameter storage and is valid only while `shader` stays
/// alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_viewproj_matrix(
    shader: *const gs_shader_t,
) -> *mut gs_sparam_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_viewproj_matrix(shader) }
    }
    #[cfg(not(windows))]
    {
        let _ = shader;
        std::ptr::null_mut()
    }
}

/// C's `gs_shader_get_world_matrix` (`d3d11-shader.cpp.hpp:494-501`): a
/// vertex shader's `"World"` parameter, or NULL for a NULL or pixel shader
/// or when the shader has no such uniform.
///
/// # Safety
/// `shader` is NULL or a live shader handle; the returned pointer borrows
/// the shader's parameter storage and is valid only while `shader` stays
/// alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_world_matrix(
    shader: *const gs_shader_t,
) -> *mut gs_sparam_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_world_matrix(shader) }
    }
    #[cfg(not(windows))]
    {
        let _ = shader;
        std::ptr::null_mut()
    }
}

/// C's `gs_shader_get_param_info` (`d3d11-shader.cpp.hpp:503-514`): writes
/// the parameter's NUL-terminated name pointer and type to `*info`; a NULL
/// `param` or `info` performs no write.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `info` is
/// NULL or a valid writable `gs_shader_param_info`. `info.name` borrows the
/// shader's string and is valid only while the shader stays alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_get_param_info(
    param: *const gs_sparam_t,
    info: *mut gs_shader_param_info,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_get_param_info(param, info) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, info);
    }
}

/// C's `gs_shader_set_bool` (`d3d11-shader.cpp.hpp:534-538`): stores `val`
/// as a 4-byte `int` (C's `shader_setval_inline` size), not a 1-byte bool.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; storing
/// mutates the owning shader's constant pack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_bool(param: *mut gs_sparam_t, val: bool) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_bool(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_float` (`d3d11-shader.cpp.hpp:540-543`): stores the
/// 4-byte `val`.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_float(param: *mut gs_sparam_t, val: f32) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_float(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_int` (`d3d11-shader.cpp.hpp:545-548`): stores the
/// 4-byte `c_int` `val`.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_int(param: *mut gs_sparam_t, val: c_int) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_int(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_matrix3` (`d3d11-shader.cpp.hpp:550-555`): converts
/// `val` to a `matrix4` (`matrix4_from_matrix3`) and stores all 64 bytes; a
/// NULL `val` leaves the value unchanged.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a valid pointer to a `matrix3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_matrix3(param: *mut gs_sparam_t, val: *const matrix3) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_matrix3(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_matrix4` (`d3d11-shader.cpp.hpp:557-560`): stores the
/// 64-byte `val`; a NULL `val` leaves the value unchanged.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a valid pointer to a `matrix4`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_matrix4(param: *mut gs_sparam_t, val: *const matrix4) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_matrix4(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_vec2` (`d3d11-shader.cpp.hpp:562-565`): stores the
/// 8-byte `val` (`sizeof(struct vec2)`); a NULL `val` leaves the value
/// unchanged.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a valid pointer to a `vec2`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_vec2(param: *mut gs_sparam_t, val: *const vec2) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_vec2(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_vec3` (`d3d11-shader.cpp.hpp:567-570`): stores 12
/// bytes (`3 * sizeof(float)`, the oracle's explicit size); a NULL `val`
/// leaves the value unchanged.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a valid pointer to a `vec3`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_vec3(param: *mut gs_sparam_t, val: *const vec3) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_vec3(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_vec4` (`d3d11-shader.cpp.hpp:572-575`): stores the
/// 16-byte `val`; a NULL `val` leaves the value unchanged.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a valid pointer to a `vec4`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_vec4(param: *mut gs_sparam_t, val: *const vec4) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_vec4(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_texture` (`d3d11-shader.cpp.hpp:577-580`): stores only
/// the pointer value (`sizeof(gs_texture_t *)`, 8 bytes on 64-bit targets),
/// not a 16-byte `gs_shader_texture`. Because upload decodes only 16-byte
/// values, this setter alone binds nothing; a 16-byte `gs_shader_texture`
/// passed to `gs_shader_set_val` carries the texture and the sRGB flag.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL or a live texture handle (only the pointer value is read and
/// stored).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_texture(param: *mut gs_sparam_t, val: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_texture(param, val) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val);
    }
}

/// C's `gs_shader_set_val` (`d3d11-shader.cpp.hpp:582-585`): copies exactly
/// `size` bytes from `val` into the parameter. Non-texture uniforms must use
/// their constant-buffer size (`4`, `8`, `12`, `16` or `64`, matching the
/// HLSL type) or the next `device_draw` rejects the pack with C's
/// `"Invalid constant data size given to shader"`. For a texture uniform a
/// 16-byte `gs_shader_texture { tex, srgb }` payload binds the texture and
/// enables the sRGB view; `size == 0` leaves the value empty, which draw
/// rejects for a non-texture uniform with `"Not all shader parameters were
/// set"`.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `val` is
/// NULL only when `size == 0` (a NULL `val` with nonzero `size` is ignored,
/// not read). For `size > 0` and non-NULL `val`, `val` is readable for
/// exactly `size` bytes; `size` should match the parameter's uniform layout
/// because upload copies the stored bytes verbatim.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_val(
    param: *mut gs_sparam_t,
    val: *const c_void,
    size: usize,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_val(param, val, size) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, val, size);
    }
}

/// C's `gs_shader_set_default` (`d3d11-shader.cpp.hpp:587-592`): stores the
/// parameter's parsed default value when it has one; an empty default or
/// NULL `param` is a no-op.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_default(param: *mut gs_sparam_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_default(param) }
    }
    #[cfg(not(windows))]
    {
        let _ = param;
    }
}

/// C's `gs_shader_set_next_sampler` (`d3d11-shader.cpp.hpp:594-597`): records
/// `sampler` as the sampler to apply on the next texture upload of `param`
/// (and clears it afterwards); NULL records no sampler.
///
/// # Safety
/// `param` is NULL or a live parameter pointer from this module; `sampler` is
/// NULL or a live sampler-state handle from `device_samplerstate_create`
/// that stays valid until the next texture upload or until it is replaced or
/// cleared.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_shader_set_next_sampler(
    param: *mut gs_sparam_t,
    sampler: *mut gs_samplerstate_t,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::shaders::gs_shader_set_next_sampler(param, sampler) }
    }
    #[cfg(not(windows))]
    {
        let _ = (param, sampler);
    }
}

// --- Monitor and debug ------------------------------------------------------------------

/// `device_is_monitor_hdr` (`d3d11-subsystem.cpp.hpp:3284-3288`):
/// whether `_monitor` is an HDR output per `GetMonitorColorInfo`; NULL
/// device or monitor returns false.
///
/// # Safety
/// `device` is NULL or a live `device_create` handle; `_monitor` is NULL
/// or a live `HMONITOR`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_is_monitor_hdr(
    _device: *mut gs_device_t,
    _monitor: *mut c_void,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::swapchain::device_is_monitor_hdr(_device, _monitor) }
    }
    #[cfg(not(windows))]
    {
        let _ = (_device, _monitor);
        false
    }
}

/// C's `device_debug_marker_begin` (`d3d11-subsystem.cpp.hpp:3290-3299`):
/// emits a PIX/RenderDoc begin event through `d3d9.dll`'s
/// `D3DPERF_BeginEvent` with the ARGB-packed color and the 64-unit UTF-16
/// marker name. `device` is ignored, so any handle (including NULL) still
/// emits; a missing `d3d9.dll` makes the call a no-op.
///
/// # Safety
/// `device` is ignored; `markername` is NULL or a NUL-terminated UTF-8
/// string; `color` is NULL or four readable `f32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_debug_marker_begin(
    device: *mut gs_device_t,
    markername: *const c_char,
    color: *const f32,
) {
    #[cfg(windows)]
    {
        let _ = device;
        // SAFETY: per the `# Safety` block above.
        unsafe { super::debug::device_debug_marker_begin(markername, color) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, markername, color);
    }
}

/// C's `device_debug_marker_end` (`d3d11-subsystem.cpp.hpp:3301-3304`):
/// emits a PIX/RenderDoc end event through `d3d9.dll`'s
/// `D3DPERF_EndEvent`. `device` is ignored; a missing `d3d9.dll` makes the
/// call a no-op.
///
/// # Safety
/// `device` is ignored; no other pointer is dereferenced.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_debug_marker_end(device: *mut gs_device_t) {
    #[cfg(windows)]
    {
        let _ = device;
        // SAFETY: per the `# Safety` block above.
        unsafe { super::debug::device_debug_marker_end() }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
    }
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

// --- Optional D3D11 extras (#7437, GRAPHICS_IMPORT_OPTIONAL) --------------

// Every export below is optional in libobs
// (`libobs/graphics/graphics-exports-windows.h:8-36`,
// `graphics-internal.h:209-215`): the loader NULL-checks it and degrades to
// a no-op, `false` or `NULL` when the backend does not export it. The
// non-Windows arms keep the documented defaults of brief section 7.6.

/// C's `device_get_duplicator_monitor_info`
/// (`d3d11-duplicator.cpp.hpp:175-225`): NULL device or out pointer is a
/// no-op returning `false`; a failed monitor lookup leaves `info` untouched.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `info` is NULL
/// or a writable `gs_monitor_info`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_get_duplicator_monitor_info(
    device: *mut gs_device_t,
    monitor_idx: c_int,
    info: *mut gs_monitor_info,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::device_get_duplicator_monitor_info(device, monitor_idx, info) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, monitor_idx, info);
        false
    }
}

/// C's `device_duplicator_get_monitor_index`
/// (`d3d11-duplicator.cpp.hpp:227-267`): the output index whose `HMONITOR`
/// matches, or -1 for NULL or an unknown monitor.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `monitor` is
/// NULL or an opaque `HMONITOR` never dereferenced.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_duplicator_get_monitor_index(
    device: *mut gs_device_t,
    monitor: *mut c_void,
) -> c_int {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::device_duplicator_get_monitor_index(device, monitor) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, monitor);
        0
    }
}

/// C's `device_duplicator_create` (`d3d11-duplicator.cpp.hpp:278-303`):
/// NULL device returns NULL; a monitor without a desktop output or a
/// duplication failure also returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_duplicator_create(
    device: *mut gs_device_t,
    monitor_idx: c_int,
) -> *mut gs_duplicator_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::device_duplicator_create(device, monitor_idx) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, monitor_idx);
        std::ptr::null_mut()
    }
}

/// C's `gs_duplicator_destroy` (`d3d11-duplicator.cpp.hpp:305-311`): NULL
/// and unknown handles are no-ops; the last reference frees the duplicator.
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_duplicator_destroy(duplicator: *mut gs_duplicator_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::gs_duplicator_destroy(duplicator) }
    }
    #[cfg(not(windows))]
    {
        let _ = duplicator;
    }
}

/// C's `gs_duplicator_update_frame`
/// (`d3d11-duplicator.cpp.hpp:335-386`): NULL returns `false`; a successful
/// `AcquireNextFrame` copies the desktop texture.
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_duplicator_update_frame(duplicator: *mut gs_duplicator_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::gs_duplicator_update_frame(duplicator) }
    }
    #[cfg(not(windows))]
    {
        let _ = duplicator;
        false
    }
}

/// C's `gs_duplicator_get_texture` (`d3d11-duplicator.cpp.hpp:388-391`):
/// NULL until the first copied frame (and for a NULL duplicator).
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_duplicator_get_texture(
    duplicator: *mut gs_duplicator_t,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::gs_duplicator_get_texture(duplicator) }
    }
    #[cfg(not(windows))]
    {
        let _ = duplicator;
        std::ptr::null_mut()
    }
}

/// C's `gs_duplicator_get_color_space` (`d3d11-duplicator.cpp.hpp:393-396`):
/// `GS_CS_SRGB` until the first copied frame (and for NULL).
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_duplicator_get_color_space(
    duplicator: *mut gs_duplicator_t,
) -> gs_color_space {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::gs_duplicator_get_color_space(duplicator) }
    }
    #[cfg(not(windows))]
    {
        let _ = duplicator;
        GS_CS_SRGB
    }
}

/// C's `gs_duplicator_get_sdr_white_level`
/// (`d3d11-duplicator.cpp.hpp:398-401`): 80 nits until the first copied
/// frame (and for NULL).
///
/// # Safety
/// `duplicator` is NULL or a handle from `device_duplicator_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_duplicator_get_sdr_white_level(
    duplicator: *mut gs_duplicator_t,
) -> f32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::duplicator::gs_duplicator_get_sdr_white_level(duplicator) }
    }
    #[cfg(not(windows))]
    {
        let _ = duplicator;
        80.0
    }
}

/// C's `device_nv12_available` (`d3d11-subsystem.cpp.hpp:3274-3277`): NULL
/// device returns `false`.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_nv12_available(device: *mut gs_device_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::device_nv12_available(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        false
    }
}

/// C's `device_p010_available` (`d3d11-subsystem.cpp.hpp:3279-3282`): NULL
/// device returns `false`.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_p010_available(device: *mut gs_device_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::device_p010_available(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        false
    }
}

/// C's `device_texture_create_nv12`
/// (`d3d11-subsystem.cpp.hpp:3481-3514`): NULL device or unsupported NV12
/// returns `false`; an unsupported device leaves the out-parameters
/// untouched.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `p_tex_y` and
/// `p_tex_uv` are NULL or valid out pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_create_nv12(
    device: *mut gs_device_t,
    p_tex_y: *mut *mut gs_texture_t,
    p_tex_uv: *mut *mut gs_texture_t,
    width: u32,
    height: u32,
    flags: u32,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::textures::device_texture_create_nv12(
                device, p_tex_y, p_tex_uv, width, height, flags,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, p_tex_y, p_tex_uv, width, height, flags);
        false
    }
}

/// C's `device_texture_create_p010`
/// (`d3d11-subsystem.cpp.hpp:3516-3549`): the P010 twin of
/// [`device_texture_create_nv12`].
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `p_tex_y` and
/// `p_tex_uv` are NULL or valid out pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_create_p010(
    device: *mut gs_device_t,
    p_tex_y: *mut *mut gs_texture_t,
    p_tex_uv: *mut *mut gs_texture_t,
    width: u32,
    height: u32,
    flags: u32,
) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe {
            super::textures::device_texture_create_p010(
                device, p_tex_y, p_tex_uv, width, height, flags,
            )
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, p_tex_y, p_tex_uv, width, height, flags);
        false
    }
}

/// C's `device_stagesurface_create_nv12`
/// (`d3d11-subsystem.cpp.hpp:3549-3565`): NULL device returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stagesurface_create_nv12(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_stagesurf_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stagesurface_create_nv12(device, width, height) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, width, height);
        std::ptr::null_mut()
    }
}

/// C's `device_stagesurface_create_p010`
/// (`d3d11-subsystem.cpp.hpp:3567-3581`): NULL device returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_stagesurface_create_p010(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_stagesurf_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_stagesurface_create_p010(device, width, height) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, width, height);
        std::ptr::null_mut()
    }
}

/// C's `device_texture_create_gdi`
/// (`d3d11-subsystem.cpp.hpp:3306-3323`): a `GS_BGRA_UNORM` render-target
/// texture with the GDI-compatible misc bit; NULL device returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_create_gdi(
    device: *mut gs_device_t,
    width: u32,
    height: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_create_gdi(device, width, height) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, width, height);
        std::ptr::null_mut()
    }
}

/// C's `gs_texture_get_dc` (`d3d11-subsystem.cpp.hpp:3337-3358`): a DC for
/// a GDI-compatible 2D texture, else NULL; the non-GDI case logs
/// `LOG_TEXTURE_NOT_GDI_COMPATIBLE`.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_get_dc(tex: *mut gs_texture_t) -> *mut c_void {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_get_dc(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        std::ptr::null_mut()
    }
}

/// C's `gs_texture_release_dc` (`d3d11-subsystem.cpp.hpp:3360-3368`):
/// releases the DC handed out by [`gs_texture_get_dc`]; NULL and non-GDI
/// textures are no-ops.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gs_texture_release_dc(tex: *mut gs_texture_t) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::gs_texture_release_dc(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
    }
}

/// C's `device_texture_open_shared`
/// (`d3d11-subsystem.cpp.hpp:3370-3383`): reopens a legacy shared handle
/// as a 2D texture; NULL device or `GS_INVALID_HANDLE` returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_open_shared(
    device: *mut gs_device_t,
    handle: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_open_shared(device, handle) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, handle);
        std::ptr::null_mut()
    }
}

/// C's `device_texture_open_nt_shared`
/// (`d3d11-subsystem.cpp.hpp:3385-3398`): opens an NT shared handle
/// through `ID3D11Device1::OpenSharedResource1`.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_open_nt_shared(
    device: *mut gs_device_t,
    handle: u32,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_open_nt_shared(device, handle) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, handle);
        std::ptr::null_mut()
    }
}

/// C's `device_texture_get_shared_handle`
/// (`d3d11-subsystem.cpp.hpp:3400-3409`): the legacy shared handle of a
/// shared 2D texture, else `GS_INVALID_HANDLE`.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_get_shared_handle(tex: *mut gs_texture_t) -> u32 {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_get_shared_handle(tex) }
    }
    #[cfg(not(windows))]
    {
        let _ = tex;
        GS_INVALID_HANDLE
    }
}

/// C's `device_texture_wrap_obj` (`d3d11-subsystem.cpp.hpp:3411-3425`):
/// wraps an existing `ID3D11Texture2D` COM object; NULL device or object
/// returns NULL.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `obj` is NULL
/// or a live `ID3D11Texture2D` COM object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_wrap_obj(
    device: *mut gs_device_t,
    obj: *mut c_void,
) -> *mut gs_texture_t {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_wrap_obj(device, obj) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, obj);
        std::ptr::null_mut()
    }
}

/// C's `device_texture_acquire_sync`
/// (`d3d11-subsystem.cpp.hpp:3427-3448`): 0 when the key is held, -1 for
/// NULL, foreign or non-2D textures, `ETIMEDOUT` on timeout.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_acquire_sync(
    tex: *mut gs_texture_t,
    key: u64,
    milliseconds: u32,
) -> c_int {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_acquire_sync(tex, key, milliseconds) }
    }
    #[cfg(not(windows))]
    {
        let _ = (tex, key, milliseconds);
        -1
    }
}

/// C's `device_texture_release_sync`
/// (`d3d11-subsystem.cpp.hpp:3450-3475`): releases the keyed mutex; -1 for
/// NULL, foreign or non-2D textures, 0 when not acquired.
///
/// # Safety
/// `tex` is NULL or a live handle from `device_texture_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_texture_release_sync(tex: *mut gs_texture_t, key: u64) -> c_int {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::textures::device_texture_release_sync(tex, key) }
    }
    #[cfg(not(windows))]
    {
        let _ = (tex, key);
        -1
    }
}

/// C's `device_register_loss_callbacks`
/// (`d3d11-subsystem.cpp.hpp:3583-3586`): appends a copy of `*callbacks`;
/// NULL device or callbacks is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `callbacks` is
/// NULL or a readable `gs_device_loss`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_register_loss_callbacks(
    device: *mut gs_device_t,
    callbacks: *const gs_device_loss,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::device_register_loss_callbacks(device, callbacks) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, callbacks);
    }
}

/// C's `device_unregister_loss_callbacks`
/// (`d3d11-subsystem.cpp.hpp:3588-3596`): erases the first callback whose
/// `data` matches; an unmatched key or NULL device is a no-op.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`; `data` is
/// opaque and never dereferenced.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_unregister_loss_callbacks(
    device: *mut gs_device_t,
    data: *mut c_void,
) {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::device_unregister_loss_callbacks(device, data) }
    }
    #[cfg(not(windows))]
    {
        let _ = (device, data);
    }
}

/// C's `device_can_adapter_fast_clear`
/// (`d3d11-subsystem.cpp.hpp:3618-3623`): NULL device returns `false`;
/// non-NVIDIA adapters always qualify.
///
/// # Safety
/// `device` is NULL or a live handle from `device_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn device_can_adapter_fast_clear(device: *mut gs_device_t) -> bool {
    #[cfg(windows)]
    {
        // SAFETY: per the `# Safety` block above.
        unsafe { super::d3d11::device_can_adapter_fast_clear(device) }
    }
    #[cfg(not(windows))]
    {
        let _ = device;
        false
    }
}
