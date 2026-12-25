//! `obs_enum_outputs()`, `obs_enum_encoders()` and `obs_enum_services()` over
//! the core's registries ([`crate::ffi::context_registry`]). The walk is
//! [`crate::enum_contexts::walk`]; the caller's callback runs under the mutex
//! of the type, as in the C.
use crate::ffi::context_registry::{self, Kind};
use core::ffi::c_void;

/// `struct obs_context_data` (the first member of an output, encoder or
/// service), opaque here.
pub type Context = c_void;

/// The caller's callback: `bool (*)(void *param, obs_*_t *entry)`.
pub type EnumProc = Option<unsafe extern "C" fn(*mut c_void, *mut Context) -> bool>;

/// # Safety
/// As [`obs_enum_outputs`].
unsafe fn enumerate(kind: Kind, enum_proc: EnumProc, param: *mut c_void) {
    // The C asserted a callback; without one there is nothing to call.
    let Some(enum_proc) = enum_proc else {
        return;
    };
    // SAFETY: the core is initialized. The snapshot keeps every object alive
    // for the callback, which gets the caller's own param and does not unwind.
    unsafe {
        crate::enum_contexts::walk(context_registry::snapshot(kind), |object| {
            context_registry::locked(kind, || enum_proc(param, object.as_ptr()))
        });
    }
}

/// Calls `enum_proc(param, output)` for a referenced snapshot of the outputs,
/// newest first, until it answers false.
///
/// # Safety
/// As for the C function: the core is initialized, `enum_proc` is a valid
/// callback for `param` that does not unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_enum_outputs(enum_proc: EnumProc, param: *mut c_void) {
    // SAFETY: by contract.
    unsafe { enumerate(Kind::Output, enum_proc, param) }
}

/// As [`obs_enum_outputs`], for the encoders.
///
/// # Safety
/// As for [`obs_enum_outputs`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_enum_encoders(enum_proc: EnumProc, param: *mut c_void) {
    // SAFETY: by contract.
    unsafe { enumerate(Kind::Encoder, enum_proc, param) }
}

/// As [`obs_enum_outputs`], for the services.
///
/// # Safety
/// As for [`obs_enum_outputs`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_enum_services(enum_proc: EnumProc, param: *mut c_void) {
    // SAFETY: by contract.
    unsafe { enumerate(Kind::Service, enum_proc, param) }
}
