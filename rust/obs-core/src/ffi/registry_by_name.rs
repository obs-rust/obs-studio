//! `obs_get_output_by_name()`, `obs_get_encoder_by_name()` and
//! `obs_get_service_by_name()` over the core's registries
//! ([`crate::ffi::context_registry`]).
//!
//! Intentional difference: when the newest object of the name is being
//! destroyed, the C answers NULL. This answers the next older one that still
//! has a reference, if there is one (#7702).
use crate::ffi::context_registry::{self, Kind};
use core::ffi::{CStr, c_char, c_void};

/// `struct obs_context_data` (the first member of an output, encoder or
/// service), opaque here.
pub type Context = c_void;

/// # Safety
/// As [`obs_get_output_by_name`].
unsafe fn lookup(kind: Kind, name: *const c_char) -> *mut Context {
    // SAFETY: the core is initialized; `name` is NULL or NUL-terminated.
    unsafe {
        let name = (!name.is_null()).then(|| CStr::from_ptr(name));
        context_registry::by_name(kind, name)
    }
}

/// Returns a new strong reference to the public output with exact name `name`,
/// or NULL if none matches.
///
/// # Safety
/// As for the C function: the core is initialized, and `name` is either NULL
/// or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_output_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards caller contract to `lookup`.
    unsafe { lookup(Kind::Output, name) }
}

/// As [`obs_get_output_by_name`], for encoders.
///
/// # Safety
/// As for [`obs_get_output_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_encoder_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards caller contract to `lookup`.
    unsafe { lookup(Kind::Encoder, name) }
}

/// As [`obs_get_output_by_name`], for services.
///
/// # Safety
/// As for [`obs_get_output_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_service_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards caller contract to `lookup`.
    unsafe { lookup(Kind::Service, name) }
}
