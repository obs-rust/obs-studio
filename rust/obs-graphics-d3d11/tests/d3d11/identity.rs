//! The device-identity exports: the values the C backend in
//! `libobs-d3d11/d3d11-subsystem.cpp.hpp` returns, pinned here. Each test
//! runs in a child process (`super::isolated`) because against the slice-1
//! stubs the export aborts the process rather than failing the test, which
//! would hide every other case.

use std::ffi::CStr;

use super::{dll, isolated};

#[test]
fn device_get_name_is_direct3d_11() {
    isolated(module_path!(), "device_get_name_is_direct3d_11", || {
        let module = dll::load();
        // SAFETY: the module exports `device_get_name` as an
        // `extern "C" fn() -> *const c_char` (the pin below fails the test
        // otherwise), and a function pointer and an object pointer have the
        // same representation on this target.
        let get_name: unsafe extern "C" fn() -> *const std::ffi::c_char =
            unsafe { std::mem::transmute(dll::require(module, "device_get_name")) };
        // SAFETY: the export returns a static NUL-terminated string the
        // module owns for the lifetime of the process.
        let name = unsafe { CStr::from_ptr(get_name()) };
        assert_eq!(name.to_str().unwrap(), "Direct3D 11");
    });
}

#[test]
fn device_get_type_is_gs_device_direct3d_11() {
    isolated(
        module_path!(),
        "device_get_type_is_gs_device_direct3d_11",
        || {
            let module = dll::load();
            // SAFETY: as above, with `extern "C" fn() -> c_int`.
            let get_type: unsafe extern "C" fn() -> std::ffi::c_int =
                unsafe { std::mem::transmute(dll::require(module, "device_get_type")) };
            // GS_DEVICE_DIRECT3D_11, `libobs/graphics/graphics.h`.
            assert_eq!(unsafe { get_type() }, 2);
        },
    );
}

#[test]
fn device_preprocessor_name_is_d3d11() {
    isolated(module_path!(), "device_preprocessor_name_is_d3d11", || {
        let module = dll::load();
        // SAFETY: as above, with `extern "C" fn() -> *const c_char`.
        let preprocessor_name: unsafe extern "C" fn() -> *const std::ffi::c_char =
            unsafe { std::mem::transmute(dll::require(module, "device_preprocessor_name")) };
        // SAFETY: as above.
        let name = unsafe { CStr::from_ptr(preprocessor_name()) };
        assert_eq!(name.to_str().unwrap(), "_D3D11");
    });
}

#[test]
fn device_gdi_texture_available_is_true() {
    isolated(
        module_path!(),
        "device_gdi_texture_available_is_true",
        || {
            let module = dll::load();
            // SAFETY: as above, with `extern "C" fn() -> bool`.
            let available: unsafe extern "C" fn() -> bool = unsafe {
                std::mem::transmute(dll::require(module, "device_gdi_texture_available"))
            };
            assert!(unsafe { available() });
        },
    );
}

#[test]
fn device_shared_texture_available_is_true() {
    isolated(
        module_path!(),
        "device_shared_texture_available_is_true",
        || {
            let module = dll::load();
            // SAFETY: as above, with `extern "C" fn() -> bool`.
            let available: unsafe extern "C" fn() -> bool = unsafe {
                std::mem::transmute(dll::require(module, "device_shared_texture_available"))
            };
            assert!(unsafe { available() });
        },
    );
}
