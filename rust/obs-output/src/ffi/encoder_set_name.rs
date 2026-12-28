//! Private encoder layout stays in C; the byte comparison belongs to the safe core.
use crate::encoder_set_name::should_rename;
use core::ffi::{CStr, c_char, c_int, c_void};

#[repr(C)]
pub struct SetNameFields {
    pub context: *mut c_void,
    pub name: *const c_char,
}

unsafe extern "C" {
    fn obs_encoder_set_name_fields(encoder: *mut c_void) -> SetNameFields;
    fn obs_context_data_setname(context: *mut c_void, name: *const c_char, names: *mut c_void);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// The context rename the setter delegates to. The export uses [`Libobs`],
/// the real `obs_context_data_setname` (obs-core since #6402); the Tier 3
/// test passes the C oracle's spy, which may not take that name in the one
/// test binary that also links obs-core.
pub trait Rename {
    /// # Safety
    /// `context` is the live encoder's context; `name` is NUL-terminated.
    unsafe fn setname(context: *mut c_void, name: *const c_char);
}

/// The libobs context rename.
pub struct Libobs;

impl Rename for Libobs {
    unsafe fn setname(context: *mut c_void, name: *const c_char) {
        // SAFETY: forwarded from the caller; NULL asks for no names.
        unsafe { obs_context_data_setname(context, name, core::ptr::null_mut()) }
    }
}

/// `obs_encoder_set_name` over the rename `R`.
///
/// # Safety
/// As [`obs_encoder_set_name`].
pub unsafe fn set_name<R: Rename>(encoder: *mut c_void, name: *const c_char) {
    if encoder.is_null() {
        // SAFETY: static format without conversion arguments.
        unsafe {
            blog(
                400,
                c"obs_encoder_set_name: Null 'encoder' parameter".as_ptr(),
            )
        };
        return;
    }
    // SAFETY: NULL was checked before taking private field addresses.
    let fields = unsafe { obs_encoder_set_name_fields(encoder) };
    // SAFETY: the caller guarantees live NUL-terminated strings. No borrow survives rename.
    let rename = unsafe {
        should_rename(
            || CStr::from_ptr(fields.name).to_bytes(),
            name.as_ref().map(|_| CStr::from_ptr(name).to_bytes()),
        )
    };
    if rename {
        // SAFETY: original name pointer and real context are valid through this call.
        unsafe { R::setname(fields.context, name) };
    }
}

/// # Safety
/// A non-null encoder must be live, with a valid context name. A non-null name
/// must be NUL-terminated. The caller provides the original setter's synchronization.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_name(encoder: *mut c_void, name: *const c_char) {
    // SAFETY: forwarded from the caller.
    unsafe { set_name::<Libobs>(encoder, name) }
}
