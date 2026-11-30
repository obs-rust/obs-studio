//! The source type owner registry (`libobs/obs-source-owners.c.h`, #6018):
//! one process-wide table behind a mutex, as the C's `source_owners` and
//! `source_owners_mutex` were. A source's unversioned ID and its module's
//! name are read through the private adapter in
//! `libobs/obs-source-owners-fields.c.h`.
use crate::source_owners::{self, Owners};
use core::ffi::{CStr, c_char, c_void};
use std::sync::{Mutex, MutexGuard, PoisonError};

unsafe extern "C" {
    fn obs_source_owners_unversioned_id(source: *const c_void) -> *const c_char;
    fn obs_source_owners_module_name(source: *const c_void) -> *const c_char;
}

static OWNERS: Mutex<Owners> = Mutex::new(Owners::new());

fn owners() -> MutexGuard<'static, Owners> {
    // A panic cannot leave the table half changed: every change is one
    // assignment or push.
    OWNERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The bytes of a C string, `None` for NULL.
///
/// # Safety
/// `text` must be NULL or a readable NUL-terminated string that outlives
/// `'a`.
unsafe fn bytes<'a>(text: *const c_char) -> Option<&'a [u8]> {
    // SAFETY: the caller's contract.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_bytes())
}

/// # Safety
/// `type_id` and `owner` must each be NULL or a readable NUL-terminated
/// string. Both are copied.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_register_source_owner(type_id: *const c_char, owner: *const c_char) {
    // SAFETY: the contract above.
    let Some(type_id) = (unsafe { bytes(type_id) }) else {
        return;
    };
    // SAFETY: the contract above.
    let owner = (!owner.is_null()).then(|| unsafe { CStr::from_ptr(owner) });
    owners().register(type_id, owner);
}

/// The owner registered for `type_id`, or NULL. The string stays valid until
/// its entry's owner is replaced or `obs_source_owners_free()` runs, as in
/// the C: a registration is made before the sources of its type exist and
/// lasts until `obs_shutdown()`.
///
/// # Safety
/// `type_id` must be NULL or a readable NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_registered_owner(type_id: *const c_char) -> *const c_char {
    // SAFETY: the contract above.
    let Some(type_id) = (unsafe { bytes(type_id) }) else {
        return core::ptr::null();
    };
    owners()
        .get(type_id)
        .map_or(core::ptr::null(), CStr::as_ptr)
}

/// Frees every registration; `obs_shutdown()` only.
#[unsafe(no_mangle)]
pub extern "C" fn obs_source_owners_free() {
    owners().clear();
}

/// # Safety
/// `source` must be NULL or a live source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_get_owner_mod_name(source: *const c_void) -> *const c_char {
    if source.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `source` is a live source; its unversioned ID is NULL or a
    // string its type info owns while the source lives.
    let id = unsafe { obs_source_owners_unversioned_id(source) };
    source_owners::owner_mod_name(
        // SAFETY: as above.
        unsafe { bytes(id) },
        |_| {
            // SAFETY: `id` is the non-NULL string just read.
            let owner = unsafe { obs_source_get_registered_owner(id) };
            (!owner.is_null()).then_some(owner)
        },
        || {
            // SAFETY: `source` is a live source; the adapter reads its
            // context's owner module, if any.
            let name = unsafe { obs_source_owners_module_name(source) };
            (!name.is_null()).then_some(name)
        },
    )
    .unwrap_or(core::ptr::null())
}
