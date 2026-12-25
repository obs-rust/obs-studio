//! The exports the C module has only on Linux and the BSDs: the imports of
//! `libobs/graphics/graphics-imports-linux.h`, and the optional
//! `device_enum_adapters` and `gs_get_adapter_count`. Placeholders, as in
//! [`super::exports`].

use std::ffi::{c_char, c_int, c_uint, c_void};

use super::exports::{gs_device_t, gs_sync_t, gs_texture_t};

/// The callback of `device_enum_adapters`: `param`, the adapter's name and its
/// index. It returns `false` to stop.
pub type gs_enum_adapters_callback =
    Option<unsafe extern "C" fn(param: *mut c_void, name: *const c_char, id: u32) -> bool>;

#[unsafe(no_mangle)]
pub extern "C" fn device_enum_adapters(
    _device: *mut gs_device_t,
    _callback: gs_enum_adapters_callback,
    _param: *mut c_void,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_get_adapter_count() -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn device_texture_create_from_dmabuf(
    _device: *mut gs_device_t,
    _width: c_uint,
    _height: c_uint,
    _drm_format: u32,
    _color_format: c_int,
    _n_planes: u32,
    _fds: *const c_int,
    _strides: *const u32,
    _offsets: *const u32,
    _modifiers: *const u64,
) -> *mut gs_texture_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_query_dmabuf_capabilities(
    _device: *mut gs_device_t,
    _dmabuf_flags: *mut c_int,
    _drm_formats: *mut *mut u32,
    _n_formats: *mut usize,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_query_dmabuf_modifiers_for_format(
    _device: *mut gs_device_t,
    _drm_format: u32,
    _modifiers: *mut *mut u64,
    _n_modifiers: *mut usize,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_texture_create_from_pixmap(
    _device: *mut gs_device_t,
    _width: u32,
    _height: u32,
    _color_format: c_int,
    _target: u32,
    _pixmap: *mut c_void,
) -> *mut gs_texture_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_query_sync_capabilities(_device: *mut gs_device_t) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_create(_device: *mut gs_device_t) -> *mut gs_sync_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_create_from_syncobj_timeline_point(
    _device: *mut gs_device_t,
    _syncobj_fd: c_int,
    _timeline_point: u64,
) -> *mut gs_sync_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_destroy(_device: *mut gs_device_t, _sync: *mut gs_sync_t) {}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_export_syncobj_timeline_point(
    _device: *mut gs_device_t,
    _sync: *mut gs_sync_t,
    _syncobj_fd: c_int,
    _timeline_point: u64,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_signal_syncobj_timeline_point(
    _device: *mut gs_device_t,
    _syncobj_fd: c_int,
    _timeline_point: u64,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_sync_wait(_device: *mut gs_device_t, _sync: *mut gs_sync_t) -> bool {
    false
}
