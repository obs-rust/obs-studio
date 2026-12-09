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

use core::ffi::{c_char, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_table_names::{self, NameHost, Removed};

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
    fn obs_context_table_name_warn_duplicate(
        context: *const obs_context_data,
        new_name: *const c_char,
    );
    fn obs_context_table_name_replace(context: Context, new_name: *mut c_char);
    fn obs_context_table_name_add(table: *mut c_void, context: Context);
    fn obs_context_table_name_listed(context: *const obs_context_data) -> bool;
    fn obs_context_table_name_delete(table: *mut c_void, context: Context);
}

/// The live C tables. Every handle is non-null: the caller's own context,
/// the mutex that guards its table, the address of that table's head, or a
/// name `obs_context_table_name_deduplicate` just allocated.
struct Live<'a> {
    tables: PhantomData<&'a mut c_void>,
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
        NonNull::new(unsafe {
            obs_context_table_name_deduplicate(table.as_ptr(), context.as_ptr())
        })
    }
    fn warn_duplicate(&mut self, context: Self::Context, new_name: Self::Name) {
        unsafe { obs_context_table_name_warn_duplicate(context.as_ptr(), new_name.as_ptr()) }
    }
    fn replace(&mut self, context: Self::Context, new_name: Self::Name) {
        unsafe { obs_context_table_name_replace(context.as_ptr(), new_name.as_ptr()) }
    }
    fn add(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_table_name_add(table.as_ptr(), context.as_ptr()) }
    }
    fn listed(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_table_name_listed(context.as_ptr()) }
    }
    fn delete(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_table_name_delete(table.as_ptr(), context.as_ptr()) }
    }
}

fn live() -> Live<'static> {
    Live {
        tables: PhantomData,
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
    context_table_names::insert(&mut live(), context, mutex, table);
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
    let removed = context_table_names::remove(
        &mut live(),
        NonNull::new(context),
        NonNull::new(mutex),
        NonNull::new(phead),
    );
    // The C asserts the table; a release build deletes from `*NULL`. A NULL
    // mutex (which the C locks; no caller passes one) leaves the table alone.
    if removed == Removed::Broken && phead.is_null() {
        panic!("obs_context_data_remove_name: listed context with a NULL table");
    }
}
