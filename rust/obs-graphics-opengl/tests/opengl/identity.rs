//! Tier 1 and Tier 3: the identity exports of the built module, against
//! their fixed values and against the original C functions
//! (`libobs-opengl/gl-subsystem.c.h`), and the failure of `device_create`.

use std::ffi::{CStr, c_char, c_int, c_void};

use obs_c_oracle as _;

use super::module;

unsafe extern "C" {
    fn oracle_gl_device_get_name() -> *const c_char;
    fn oracle_gl_device_get_type() -> c_int;
    fn oracle_gl_device_preprocessor_name() -> *const c_char;
}

type GetString = unsafe extern "C" fn() -> *const c_char;

fn module_string(name: &str) -> String {
    let module = module::load();
    // SAFETY: both callers name an export with this signature, which returns
    // a static string; it is copied before the module is unloaded.
    unsafe {
        let get = module.get::<GetString>(name.as_bytes()).unwrap();
        CStr::from_ptr(get()).to_str().unwrap().to_owned()
    }
}

fn oracle_string(get: GetString) -> String {
    // SAFETY: the C functions return string literals.
    unsafe { CStr::from_ptr(get()) }
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn device_get_name_matches_c() {
    let name = module_string("device_get_name");
    assert_eq!(name, "OpenGL");
    assert_eq!(name, oracle_string(oracle_gl_device_get_name));
}

#[test]
fn device_preprocessor_name_matches_c() {
    let name = module_string("device_preprocessor_name");
    assert_eq!(name, "_OPENGL");
    assert_eq!(name, oracle_string(oracle_gl_device_preprocessor_name));
}

#[test]
fn device_get_type_matches_c() {
    let module = module::load();
    // SAFETY: the export and the C function take nothing and return an int.
    let (rust, c) = unsafe {
        let get = module
            .get::<unsafe extern "C" fn() -> c_int>(b"device_get_type")
            .unwrap();
        (get(), oracle_gl_device_get_type())
    };
    assert_eq!(rust, 1, "GS_DEVICE_OPENGL");
    assert_eq!(rust, c);
}

/// Not the C's behavior: until the device slice, creating one always fails.
#[test]
fn device_create_reports_not_supported_and_no_device() {
    let module = module::load();
    let mut device = std::ptr::dangling_mut::<c_void>();
    // SAFETY: the export has this signature, and `device` is valid to write.
    let result = unsafe {
        let create = module
            .get::<unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int>(b"device_create")
            .unwrap();
        create(&raw mut device, 0)
    };
    assert_eq!(result, -3, "GS_ERROR_NOT_SUPPORTED");
    assert!(device.is_null());
}
