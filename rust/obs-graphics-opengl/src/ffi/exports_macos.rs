//! The exports the C module has only on macOS: the imports of
//! `libobs/graphics/graphics-imports-macos.h`. Placeholders, as in
//! [`super::exports`].

use std::ffi::c_void;

use super::exports::{gs_device_t, gs_texture_t};

#[unsafe(no_mangle)]
pub extern "C" fn device_texture_create_from_iosurface(
    _dev: *mut gs_device_t,
    _iosurf: *mut c_void,
) -> *mut gs_texture_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn device_texture_open_shared(
    _dev: *mut gs_device_t,
    _handle: u32,
) -> *mut gs_texture_t {
    std::ptr::null_mut()
}

#[unsafe(no_mangle)]
pub extern "C" fn gs_texture_rebind_iosurface(
    _texture: *mut gs_texture_t,
    _iosurf: *mut c_void,
) -> bool {
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn device_shared_texture_available() -> bool {
    false
}
