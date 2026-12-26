//! C ABI for `libobs/obs-context-setname.c.h` (#6402).
//!
//! The two functions are private (`obs-internal.h`): the source, canvas and
//! encoder renames call them inside libobs,
//! so the shims stay hidden (`libobs/cmake/rust-hidden.d`). The private
//! `struct obs_context_data` fields, the rename cache, the uthash table
//! operations, the mutex calls, the unnamed and unique-name rules and the
//! warning stay behind the thin C adapters in
//! `libobs/obs-context-setname-fields.c.h`; Rust mirrors no C struct layout
//! and never reads a name. A table is the address of its head, passed
//! through as given.

use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_setname::{self, Names, RenameHost, Renamed};
use crate::ffi::context_names::{
    obs_context_name_deduplicate_table, obs_context_name_hints_forget,
};
use crate::ffi::context_registry::{self, Held, name_is_taken};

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

/// `struct obs_context_names`: the old and the new name of one rename, valid
/// until the context is freed.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(non_camel_case_types)]
pub struct obs_context_names {
    pub prev_name: *const c_char,
    pub new_name: *const c_char,
}

impl obs_context_names {
    /// Both NULL, for a rename to fill in.
    pub const EMPTY: Self = Self {
        prev_name: core::ptr::null(),
        new_name: core::ptr::null(),
    };
}

type Context = *mut obs_context_data;
type Mutex = *mut pthread_mutex_t;

unsafe extern "C" {
    fn obs_context_setname_table_mutex(context: *const obs_context_data) -> Mutex;
    fn obs_context_setname_rename_mutex(context: Context) -> Mutex;
    fn obs_context_setname_lock(mutex: Mutex);
    fn obs_context_setname_unlock(mutex: Mutex);
    fn obs_context_setname_delete(table: *mut c_void, context: Context);
    fn obs_context_setname_name(context: *const obs_context_data) -> *mut c_char;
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
    /// The registry that the table of this call is now (#7702). It is only
    /// used where the hash table is: under the table's mutex.
    registry: Option<Held>,
    /// The context stays in that registry for the rename, without a name.
    keeps_place: bool,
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
        match &self.registry {
            Some(sources) => {
                if self.keeps_place {
                    sources.rename(context.cast(), None);
                } else {
                    sources.remove(context.cast());
                }
                obs_context_name_hints_forget(sources.as_table());
            }
            None => unsafe { obs_context_setname_delete(table.as_ptr(), context.as_ptr()) },
        }
    }
    fn name(&mut self, context: Self::Context) -> Option<Self::Name> {
        NonNull::new(unsafe { obs_context_setname_name(context.as_ptr()) })
    }
    fn cache_name(&mut self, context: Self::Context) {
        unsafe { obs_context_setname_cache_name(context.as_ptr()) }
    }
    fn deduplicate(&mut self, table: Self::Table, name: Self::Requested) -> Option<Self::Name> {
        NonNull::new(match &self.registry {
            Some(sources) => unsafe {
                obs_context_name_deduplicate_table(
                    name.as_ptr(),
                    Some(name_is_taken),
                    sources.as_table(),
                )
            },
            None => unsafe { obs_context_setname_deduplicate(table.as_ptr(), name.as_ptr()) },
        })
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
        let name = self.name(context).map_or(&b""[..], |name| {
            unsafe { CStr::from_ptr(name.as_ptr()) }.to_bytes()
        });
        match &self.registry {
            Some(sources) if self.keeps_place => sources.rename(context.cast(), Some(name)),
            // A renamed source becomes the newest one, as in the C.
            Some(sources) => sources.insert(context.cast(), name),
            None => unsafe { obs_context_setname_add(table.as_ptr(), context.as_ptr()) },
        }
    }
}

/// # Safety
/// `table` is NULL or the address of a table head; its mutex is held wherever
/// the C uses the table.
unsafe fn live(table: Option<NonNull<c_void>>) -> Live<'static> {
    Live {
        tables: PhantomData,
        // SAFETY: by contract.
        registry: table.and_then(|table| unsafe { Held::of_table(table) }),
        keeps_place: false,
    }
}

fn raw_names(names: Names<NonNull<c_char>>) -> obs_context_names {
    let raw = |name: Option<NonNull<c_char>>| {
        name.map_or(core::ptr::null(), |name| name.as_ptr().cast_const())
    };
    obs_context_names {
        prev_name: raw(names.previous),
        new_name: raw(names.new),
    }
}

/// Hand the names of a rename to a caller that asked for them.
///
/// # Safety
///
/// `out` is NULL or writable.
unsafe fn hand_out(names: Names<NonNull<c_char>>, out: *mut obs_context_names) {
    if let Some(out) = NonNull::new(out) {
        // SAFETY: the caller's contract.
        unsafe { out.write(raw_names(names)) };
    }
}

/// Same contract as C `obs_context_data_setname`: under the context's
/// rename-cache mutex, keep its old name in the rename cache and give it a
/// copy of `name` (the next unnamed name for a NULL or empty one). `names`,
/// when not NULL, gets the old and the new name. A listed encoder is renamed
/// under the lock of its registry, taken first (#7702).
///
/// # Safety
///
/// `context` is a live, initialized context; `name` is NULL or
/// NUL-terminated; `names` is NULL or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_setname(
    context: Context,
    name: *const c_char,
    names: *mut obs_context_names,
) {
    let Some(context) = NonNull::new(context) else {
        // The C dereferences it.
        panic!("obs_context_data_setname: NULL context");
    };
    // SAFETY: a live context, and the closure only changes its name.
    let renamed = unsafe {
        context_registry::rename(context.cast(), || {
            context_setname::setname(&mut live(None), context, NonNull::new(name.cast_mut()))
        })
    };
    // SAFETY: the caller's contract.
    unsafe { hand_out(renamed, names) };
}

/// Same contract as C `obs_context_data_setname_ht`: under the context's
/// table mutex, then its rename-cache mutex, take it out of the table at
/// `phead`, rename it (made unique, with a warning, when `name` is taken
/// there) and add it again. `names`, when not NULL, gets the old and the new
/// name.
///
/// # Safety
///
/// `context` is a live, initialized context in the table whose head
/// `phead` points at (a `struct obs_context_data **`), guarded by the mutex
/// stored in the context; `name` is NULL or NUL-terminated; `names` is NULL
/// or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_setname_ht(
    context: Context,
    name: *const c_char,
    phead: *mut c_void,
    names: *mut obs_context_names,
) {
    let (Some(context), Some(table)) = (NonNull::new(context), NonNull::new(phead)) else {
        // The C dereferences both.
        panic!("obs_context_data_setname_ht: NULL context or table");
    };
    // SAFETY: by contract; `setname_ht` uses the table under its mutex.
    let mut host = unsafe { live(Some(table)) };
    match context_setname::setname_ht(&mut host, context, NonNull::new(name.cast_mut()), table) {
        // SAFETY: the caller's contract.
        Renamed::Renamed(renamed) => unsafe { hand_out(renamed, names) },
        // The C locks a NULL table mutex (a context never put in a table; no
        // caller renames one in a table).
        Renamed::Broken => panic!("obs_context_data_setname_ht: context has no table mutex"),
    }
}

/// A requested name that was taken in the list, still to be logged.
#[must_use = "log it after the unlock"]
pub struct RenameDuplicate(context_setname::Duplicate<NonNull<c_char>, NonNull<c_char>>);

impl RenameDuplicate {
    /// The warning. It runs the log handler, so no lock may be held. The
    /// requested name and the context, which owns the new one, are still alive.
    pub fn log(self) {
        // SAFETY: both are NUL-terminated, and the new name lives as long as the
        // context, in its rename cache after another rename.
        unsafe {
            obs_context_setname_warn_duplicate(self.0.requested.as_ptr(), self.0.unique.as_ptr());
        }
    }
}

/// [`obs_context_data_setname_ht`] in a registry the caller has locked. The
/// context keeps its place there. Its own table mutex is not taken: for a
/// canvas's scene that is the global sources mutex (#7742). No C symbol.
///
/// # Safety
/// `context` is alive and in the registry, which is locked; `name` is NULL or
/// NUL-terminated.
pub(super) unsafe fn setname_in_registry(
    registry: &Held,
    context: NonNull<obs_context_data>,
    name: *const c_char,
) -> (obs_context_names, Option<RenameDuplicate>) {
    let table = NonNull::new(registry.as_table()).expect("the address of a slot");
    let mut host = Live {
        tables: PhantomData,
        registry: Some(*registry),
        keeps_place: true,
    };
    let (names, duplicate) = context_setname::setname_in_locked_table(
        &mut host,
        context,
        NonNull::new(name.cast_mut()),
        table,
    );
    (raw_names(names), duplicate.map(RenameDuplicate))
}
