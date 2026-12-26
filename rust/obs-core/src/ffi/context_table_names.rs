//! C ABI for `libobs/obs-context-table-names.c.h` (#6398).
//!
//! The two functions are private (`obs-internal.h`): source init and
//! destroy, canvas create and destroy and a canvas's own source list call
//! them inside libobs, so the shims stay hidden (`libobs/cmake/rust-hidden.d`).
//! The private `struct obs_context_data` fields, the uthash table operations,
//! the mutex calls, the unique-name rule, the warning and the name's
//! replacement stay behind the thin C adapters in
//! `libobs/obs-context-table-names-fields.c.h`; Rust mirrors no C struct
//! layout. A table is the address of its head, passed through as given.

use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_table_names::{self, NameHost, Removed};
use crate::ffi::context_names::{
    obs_context_name_deduplicate_table, obs_context_name_hints_forget,
};
use crate::ffi::context_registry::{self, Held, Kind, name_is_taken};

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
    fn obs_context_table_name_set_mutex(context: Context, mutex: Mutex);
    fn obs_context_table_name_lock(mutex: Mutex);
    fn obs_context_table_name_unlock(mutex: Mutex);
    fn obs_context_table_name_deduplicate(
        table: *mut c_void,
        context: *const obs_context_data,
    ) -> *mut c_char;
    fn obs_context_table_name_warn_duplicate(name: *mut c_char, new_name: *const c_char);
    fn obs_context_table_name_replace(context: Context, new_name: *mut c_char) -> *mut c_char;
    fn obs_context_table_name_get(context: *const obs_context_data) -> *const c_char;
    fn obs_context_table_name_add(table: *mut c_void, context: Context);
    fn obs_context_table_name_listed(context: *const obs_context_data) -> bool;
    fn obs_context_table_name_delete(table: *mut c_void, context: Context);
}

/// The live C tables. Every handle is non-null: the caller's own context,
/// the mutex that guards its table, the address of that table's head, or a
/// name `obs_context_table_name_deduplicate` just allocated.
struct Live<'a> {
    tables: PhantomData<&'a mut c_void>,
    /// The registry that the table of this call is now (#7702). It is only
    /// used where the hash table is: under the table's mutex.
    registry: Option<Held>,
}

// SAFETY (every call below): the shims' callers pass a live context, an
// initialized mutex and the address of the head of the table that mutex
// guards (the C's own contract); the table is only touched under it, and a
// new name goes from the deduplication straight to the warning and into the
// context, which takes it.
impl NameHost for Live<'_> {
    type Context = NonNull<obs_context_data>;
    type Mutex = NonNull<pthread_mutex_t>;
    type Table = NonNull<c_void>;
    type Name = NonNull<c_char>;

    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex) {
        unsafe { obs_context_table_name_set_mutex(context.as_ptr(), mutex.as_ptr()) }
    }
    fn lock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_table_name_lock(mutex.as_ptr()) }
    }
    fn unlock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_table_name_unlock(mutex.as_ptr()) }
    }
    fn deduplicate(&mut self, table: Self::Table, context: Self::Context) -> Option<Self::Name> {
        NonNull::new(match &self.registry {
            Some(sources) => unsafe {
                let name = obs_context_table_name_get(context.as_ptr());
                obs_context_name_deduplicate_table(name, Some(name_is_taken), sources.as_table())
            },
            None => unsafe { obs_context_table_name_deduplicate(table.as_ptr(), context.as_ptr()) },
        })
    }
    fn warn_duplicate(&mut self, duplicate: Names) {
        Duplicate(duplicate).log();
    }
    fn replace(&mut self, context: Self::Context, new_name: Self::Name) -> Self::Name {
        let old = unsafe { obs_context_table_name_replace(context.as_ptr(), new_name.as_ptr()) };
        NonNull::new(old).expect("a name that is taken")
    }
    fn add(&mut self, table: Self::Table, context: Self::Context) {
        match &self.registry {
            Some(sources) => sources.insert(context.cast(), unsafe { name(context) }),
            None => unsafe { obs_context_table_name_add(table.as_ptr(), context.as_ptr()) },
        }
    }
    fn listed(&mut self, context: Self::Context) -> bool {
        match &self.registry {
            // The C reads this without the lock; a registry needs it.
            Some(_) => unsafe { context_registry::contains(Kind::PublicSource, context.cast()) },
            None => unsafe { obs_context_table_name_listed(context.as_ptr()) },
        }
    }
    fn delete(&mut self, table: Self::Table, context: Self::Context) {
        match &self.registry {
            Some(sources) => {
                sources.remove(context.cast());
                forget_hints(sources);
            }
            None => unsafe { obs_context_table_name_delete(table.as_ptr(), context.as_ptr()) },
        }
    }
}

type Names = context_table_names::Duplicate<NonNull<c_char>>;

/// A name that was taken in the list, still to be logged.
#[must_use = "log it after the unlock"]
pub struct Duplicate(Names);

impl Duplicate {
    /// The warning. It runs the log handler, so no lock may be held. The context
    /// must still be alive: it owns the new name.
    pub fn log(self) {
        // SAFETY: the old name is this value's; the new one lives as long as the
        // context, in its rename cache after another rename.
        unsafe {
            obs_context_table_name_warn_duplicate(self.0.taken.as_ptr(), self.0.unique.as_ptr());
        }
    }
}

/// Drop what is known about free names in `registry`: a name has left it.
pub(super) fn forget_hints(registry: &Held) {
    obs_context_name_hints_forget(registry.as_table());
}

/// Add `context` to a registry the caller has locked, under a free name when its
/// own is taken.
///
/// # Safety
/// `context` is alive and not in the registry, which is locked.
pub(super) unsafe fn insert_in_registry(
    registry: &Held,
    context: NonNull<obs_context_data>,
) -> Option<Duplicate> {
    let table = NonNull::new(registry.as_table()).expect("the address of a slot");
    let mut host = Live {
        tables: PhantomData,
        registry: Some(*registry),
    };
    context_table_names::insert_in_locked_table(&mut host, context, table).map(Duplicate)
}

/// `context->name`, or an empty one for NULL.
///
/// # Safety
/// `context` is alive, and its name is not replaced while the result is used.
unsafe fn name<'a>(context: NonNull<obs_context_data>) -> &'a [u8] {
    // SAFETY: by contract; the name is NULL or NUL-terminated.
    unsafe {
        let name = obs_context_table_name_get(context.as_ptr());
        if name.is_null() {
            b""
        } else {
            CStr::from_ptr(name).to_bytes()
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
    }
}

/// Same contract as C `obs_context_data_insert_name`: store `mutex` in the
/// context, then under it add the context to the table at `pfirst`, after
/// renaming it when its name is already in that table.
///
/// # Safety
///
/// `context` is a live context that is in no name table, `mutex` an
/// initialized mutex that guards the table whose head `pfirst` points at (a
/// `struct obs_context_data **`), as the C asserts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_insert_name(
    context: Context,
    mutex: Mutex,
    pfirst: *mut c_void,
) {
    let (Some(context), Some(mutex), Some(table)) = (
        NonNull::new(context),
        NonNull::new(mutex),
        NonNull::new(pfirst),
    ) else {
        // The C asserts all three; a release build dereferences them.
        panic!("obs_context_data_insert_name: NULL context, mutex or table");
    };
    // SAFETY: by contract; `insert` uses the table under `mutex`.
    let mut host = unsafe { live(Some(table)) };
    context_table_names::insert(&mut host, context, mutex, table);
}

/// Same contract as C `obs_context_data_remove_name`: under `mutex`, take
/// the context out of the table at `phead`; nothing for a NULL context or
/// one that was never added.
///
/// # Safety
///
/// `context` is NULL or a live context; one that was added is in the table
/// at `phead`, and `mutex` guards that table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_remove_name(
    context: Context,
    mutex: Mutex,
    phead: *mut c_void,
) {
    let table = NonNull::new(phead);
    // SAFETY: by contract; `remove` uses the table under `mutex`.
    let mut host = unsafe { live(table) };
    let removed =
        context_table_names::remove(&mut host, NonNull::new(context), NonNull::new(mutex), table);
    // The C asserts the table; a release build deletes from `*NULL`. A NULL
    // mutex (which the C locks; no caller passes one) leaves the table alone.
    if removed == Removed::Broken && phead.is_null() {
        panic!("obs_context_data_remove_name: listed context with a NULL table");
    }
}
