//! Private-layout access and the original libobs ownership boundary.
use core::ffi::{CStr, c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_source_settings_getter_ref(source: *const c_void) -> *mut c_void;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// # Safety
/// A non-null source must be live and readable, as required by the C API.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_settings(source: *const c_void) -> *mut c_void {
    crate::settings_getter::get(
        (!source.is_null()).then_some(source),
        |source| {
            // SAFETY: a non-NULL live source; the accessor returns a new
            // reference, or NULL for a source without settings.
            unsafe { obs_source_settings_getter_ref(source) }
        },
        |name: &'static CStr| {
            // SAFETY: both strings are static and the variadic argument matches %s.
            unsafe { blog(400, c"%s: Null 'source' parameter".as_ptr(), name.as_ptr()) }
        },
    )
}
