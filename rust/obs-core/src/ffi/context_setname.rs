//! C ABI for `libobs/obs-context-setname.c.h` (#6402).
//!
//! The two functions are private (`obs-internal.h`): the source, canvas and
//! encoder renames and a canvas's own source list call them inside libobs,
//! so the shims stay hidden (`libobs/cmake/rust-hidden.d`). The private
//! `struct obs_context_data` fields, the rename cache, the uthash table
//! operations, the mutex calls, the unnamed and unique-name rules and the
//! warning stay behind the thin C adapters in
//! `libobs/obs-context-setname-fields.c.h`; Rust mirrors no C struct layout
//! and never reads a name. A table is the address of its head, passed
//! through as given.

use core::ffi::{c_char, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_setname::{self, RenameHost, Renamed};

/// Opaque `struct obs_context_data`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_context_data {
    _private: [u8; 0],
}

/// Opaque `pthread_mutex_t`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct pthread_mutex_t {
    _private: [u8; 0],
}

type Context = *mut obs_context_data;
type Mutex = *mut pthread_mutex_t;

unsafe extern "C" {
    fn obs_context_setname_table_mutex(context: *const obs_context_data) -> Mutex;
    fn obs_context_setname_rename_mutex(context: Context) -> Mutex;
    fn obs_context_setname_lock(mutex: Mutex);
    fn obs_context_setname_unlock(mutex: Mutex);
    fn obs_context_setname_delete(table: *mut c_void, context: Context);
    fn obs_context_setname_has_name(context: *const obs_context_data) -> bool;
    fn obs_context_setname_cache_name(context: Context);
    fn obs_context_setname_deduplicate(table: *mut c_void, name: *const c_char) -> *mut c_char;
    fn obs_context_setname_warn_duplicate(name: *const c_char, new_name: *const c_char);
    fn obs_context_setname_assign(context: Context, new_name: *mut c_char);
    fn obs_context_setname_assign_dup(context: Context, name: *const c_char);
    fn obs_context_setname_add(table: *mut c_void, context: Context);
}

/// The live C contexts and tables. Every handle is non-null: the caller's
/// own context, a mutex read from it, the address of its table's head, the
/// caller's requested name or a name `obs_context_setname_deduplicate` just
/// allocated.
struct Live<'a> {
    tables: PhantomData<&'a mut c_void>,
}

// SAFETY (every call below): the shims' callers pass a live, initialized
// context, a NUL-terminated name or NULL and, for the table rename, the
// address of the head of the table the context is in, which the context's
// own table mutex guards (the C's own contract); the table is only touched
// under it, and a new name goes from the deduplication straight to the
// warning and into the context, which takes it.
impl RenameHost for Live<'_> {
    type Context = NonNull<obs_context_data>;
    type Mutex = NonNull<pthread_mutex_t>;
    type Table = NonNull<c_void>;
    type Requested = NonNull<c_char>;
    type Name = NonNull<c_char>;

    fn table_mutex(&mut self, context: Self::Context) -> Option<Self::Mutex> {
        NonNull::new(unsafe { obs_context_setname_table_mutex(context.as_ptr()) })
    }
    fn rename_mutex(&mut self, context: Self::Context) -> Self::Mutex {
        let mutex = unsafe { obs_context_setname_rename_mutex(context.as_ptr()) };
        // The address of a field of a live context.
        NonNull::new(mutex).expect("&context->rename_cache_mutex is never NULL")
    }
    fn lock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_setname_lock(mutex.as_ptr()) }
    }
    fn unlock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_setname_unlock(mutex.as_ptr()) }
    }
    fn delete(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_setname_delete(table.as_ptr(), context.as_ptr()) }
    }
    fn has_name(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_setname_has_name(context.as_ptr()) }
    }
    fn cache_name(&mut self, context: Self::Context) {
        unsafe { obs_context_setname_cache_name(context.as_ptr()) }
    }
    fn deduplicate(&mut self, table: Self::Table, name: Self::Requested) -> Option<Self::Name> {
        NonNull::new(unsafe { obs_context_setname_deduplicate(table.as_ptr(), name.as_ptr()) })
    }
    fn warn_duplicate(&mut self, name: Self::Requested, new_name: Self::Name) {
        unsafe { obs_context_setname_warn_duplicate(name.as_ptr(), new_name.as_ptr()) }
    }
    fn assign(&mut self, context: Self::Context, new_name: Self::Name) {
        unsafe { obs_context_setname_assign(context.as_ptr(), new_name.as_ptr()) }
    }
    fn assign_dup(&mut self, context: Self::Context, name: Option<Self::Requested>) {
        let name = name.map_or(core::ptr::null(), |name| name.as_ptr().cast_const());
        unsafe { obs_context_setname_assign_dup(context.as_ptr(), name) }
    }
    fn add(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_setname_add(table.as_ptr(), context.as_ptr()) }
    }
}

fn live() -> Live<'static> {
    Live {
        tables: PhantomData,
    }
}

/// Same contract as C `obs_context_data_setname`: under the context's
/// rename-cache mutex, keep its old name in the rename cache and give it a
/// copy of `name` (the next unnamed name for a NULL or empty one).
///
/// # Safety
///
/// `context` is a live, initialized context; `name` is NULL or
/// NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_setname(context: Context, name: *const c_char) {
    let Some(context) = NonNull::new(context) else {
        // The C dereferences it.
        panic!("obs_context_data_setname: NULL context");
    };
    context_setname::setname(&mut live(), context, NonNull::new(name.cast_mut()));
}

/// Same contract as C `obs_context_data_setname_ht`: under the context's
/// table mutex, then its rename-cache mutex, take it out of the table at
/// `phead`, rename it (made unique, with a warning, when `name` is taken
/// there) and add it again.
///
/// # Safety
///
/// `context` is a live, initialized context in the table whose head
/// `phead` points at (a `struct obs_context_data **`), guarded by the mutex
/// stored in the context; `name` is NULL or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_setname_ht(
    context: Context,
    name: *const c_char,
    phead: *mut c_void,
) {
    let (Some(context), Some(table)) = (NonNull::new(context), NonNull::new(phead)) else {
        // The C dereferences both.
        panic!("obs_context_data_setname_ht: NULL context or table");
    };
    let renamed =
        context_setname::setname_ht(&mut live(), context, NonNull::new(name.cast_mut()), table);
    // The C locks a NULL table mutex (a context never put in a table; no
    // caller renames one in a table).
    if renamed == Renamed::Broken {
        panic!("obs_context_data_setname_ht: context has no table mutex");
    }
}
