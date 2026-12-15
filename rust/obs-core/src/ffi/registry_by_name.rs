//! `obs_get_output_by_name()`, `obs_get_encoder_by_name()` and
//! `obs_get_service_by_name()` over C-owned state: each kind's list mutex,
//! list head, hash-table check/lookup, entry privacy/name/next reads and safe
//! addref helper behind the private adapters of
//! `libobs/obs-registry-by-name-fields.c.h`. The lookup logic is the safe
//! core's ([`crate::registry_by_name::get_context_by_name`]).
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};

/// `struct obs_context_data` (the first member of an output, encoder or
/// service), opaque here.
pub type Context = c_void;

/// The adapters' kind argument.
const OUTPUTS: u32 = 0;
const ENCODERS: u32 = 1;
const SERVICES: u32 = 2;

unsafe extern "C" {
    fn obs_registry_by_name_lock(kind: u32);
    fn obs_registry_by_name_unlock(kind: u32);
    fn obs_registry_by_name_first(kind: u32) -> *mut Context;
    fn obs_registry_by_name_has_hash_table(first: *const Context) -> bool;
    fn obs_registry_by_name_hash_find(first: *mut Context, name: *const c_char) -> *mut Context;
    fn obs_registry_by_name_is_private(context: *const Context) -> bool;
    fn obs_registry_by_name_name(context: *const Context) -> *const c_char;
    fn obs_registry_by_name_next(context: *const Context) -> *mut Context;
    fn obs_registry_by_name_addref_safe(kind: u32, context: *mut Context) -> *mut Context;
}

struct Kind {
    kind: u32,
}

impl crate::registry_by_name::NameRegistry for Kind {
    type Entry = NonNull<Context>;

    fn lock(&mut self) {
        // SAFETY: locks the initialized core's list mutex for this kind.
        unsafe { obs_registry_by_name_lock(self.kind) }
    }

    fn unlock(&mut self) {
        // SAFETY: paired with this lookup's own `lock`.
        unsafe { obs_registry_by_name_unlock(self.kind) }
    }

    fn first(&mut self) -> Option<NonNull<Context>> {
        // SAFETY: read under the kind's list mutex, which `lock` holds.
        NonNull::new(unsafe { obs_registry_by_name_first(self.kind) })
    }

    fn has_hash_table(&mut self, first: NonNull<Context>) -> bool {
        // SAFETY: `first` is the live list head under the kind's list mutex.
        unsafe { obs_registry_by_name_has_hash_table(first.as_ptr()) }
    }

    fn hash_find(&mut self, first: NonNull<Context>, name: &CStr) -> Option<NonNull<Context>> {
        // SAFETY: `first` carries a uthash table under the kind's list mutex
        // and `name` is a valid NUL-terminated C string.
        NonNull::new(unsafe { obs_registry_by_name_hash_find(first.as_ptr(), name.as_ptr()) })
    }

    fn is_private(&mut self, entry: NonNull<Context>) -> bool {
        // SAFETY: `entry` is a listed context under the kind's list mutex.
        unsafe { obs_registry_by_name_is_private(entry.as_ptr()) }
    }

    fn entry_name(&mut self, entry: NonNull<Context>) -> Option<&CStr> {
        // SAFETY: `entry` is a listed context under the kind's list mutex.
        let ptr = unsafe { obs_registry_by_name_name(entry.as_ptr()) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: `context->name` is a NUL-terminated C string owned by
            // the context and kept alive while the kind's list mutex is held.
            Some(unsafe { CStr::from_ptr(ptr) })
        }
    }

    fn next(&mut self, entry: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: `entry` is a listed context under the kind's list mutex.
        NonNull::new(unsafe { obs_registry_by_name_next(entry.as_ptr()) })
    }

    fn addref_safe(&mut self, entry: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: `entry` is a matched context of this kind under its list
        // mutex; the adapter answers it or NULL for one being destroyed.
        NonNull::new(unsafe { obs_registry_by_name_addref_safe(self.kind, entry.as_ptr()) })
    }
}

unsafe fn lookup(kind: u32, name: *const c_char) -> *mut Context {
    let name = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract guarantees a valid NUL-terminated C string
        // when `name` is non-NULL.
        Some(unsafe { CStr::from_ptr(name) })
    };
    crate::registry_by_name::get_context_by_name(&mut Kind { kind }, name)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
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
    unsafe { lookup(OUTPUTS, name) }
}

/// As [`obs_get_output_by_name`], for encoders.
///
/// # Safety
/// As for [`obs_get_output_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_encoder_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards caller contract to `lookup`.
    unsafe { lookup(ENCODERS, name) }
}

/// As [`obs_get_output_by_name`], for services.
///
/// # Safety
/// As for [`obs_get_output_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_service_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards caller contract to `lookup`.
    unsafe { lookup(SERVICES, name) }
}
