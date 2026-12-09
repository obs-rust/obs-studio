//! C ABI for `libobs/obs-context-uuid.c.h` (#6394).
//!
//! The two functions are private (`obs-internal.h`): source init and
//! destroy and canvas create and destroy call them inside libobs, so the
//! shims stay hidden (`libobs/cmake/rust-hidden.d`). The private
//! `struct obs_context_data` fields, the uthash table operations, the mutex
//! calls, the warning and the UUID's replacement stay behind the thin C
//! adapters in `libobs/obs-context-uuid-fields.c.h`; Rust mirrors no C struct
//! layout. A table is the address of its head, passed through as given.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_uuid::{self, UuidHost};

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
    fn obs_context_uuid_set_mutex(context: Context, mutex: Mutex);
    fn obs_context_uuid_lock(mutex: Mutex);
    fn obs_context_uuid_unlock(mutex: Mutex);
    fn obs_context_uuid_has_uuid(context: *const obs_context_data) -> bool;
    fn obs_context_uuid_taken(table: *mut c_void, context: *const obs_context_data) -> bool;
    fn obs_context_uuid_warn_duplicate(context: *const obs_context_data);
    fn obs_context_uuid_regenerate(context: Context);
    fn obs_context_uuid_add(table: *mut c_void, context: Context);
    fn obs_context_uuid_delete(table: *mut c_void, context: Context);
}

/// The live C tables. Every handle is non-null: the caller's own context,
/// the mutex that guards its table, or the address of that table's head.
struct Live<'a> {
    tables: PhantomData<&'a mut c_void>,
}

// SAFETY (every call below): the shims' callers pass a live context, an
// initialized mutex and the address of the head of the table that mutex
// guards (the C's own contract); the table is only touched under it.
impl UuidHost for Live<'_> {
    type Context = NonNull<obs_context_data>;
    type Mutex = NonNull<pthread_mutex_t>;
    type Table = NonNull<c_void>;

    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex) {
        unsafe { obs_context_uuid_set_mutex(context.as_ptr(), mutex.as_ptr()) }
    }
    fn lock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_uuid_lock(mutex.as_ptr()) }
    }
    fn unlock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_uuid_unlock(mutex.as_ptr()) }
    }
    fn has_uuid(&mut self, context: Self::Context) -> bool {
        unsafe { obs_context_uuid_has_uuid(context.as_ptr()) }
    }
    fn taken(&mut self, table: Self::Table, context: Self::Context) -> bool {
        unsafe { obs_context_uuid_taken(table.as_ptr(), context.as_ptr()) }
    }
    fn warn_duplicate(&mut self, context: Self::Context) {
        unsafe { obs_context_uuid_warn_duplicate(context.as_ptr()) }
    }
    fn regenerate(&mut self, context: Self::Context) {
        unsafe { obs_context_uuid_regenerate(context.as_ptr()) }
    }
    fn add(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_uuid_add(table.as_ptr(), context.as_ptr()) }
    }
    fn delete(&mut self, table: Self::Table, context: Self::Context) {
        unsafe { obs_context_uuid_delete(table.as_ptr(), context.as_ptr()) }
    }
}

fn live() -> Live<'static> {
    Live {
        tables: PhantomData,
    }
}

/// Same contract as C `obs_context_data_insert_uuid`: store `mutex` in the
/// context, then under it add the context to the table at `pfirst_uuid`,
/// after replacing a UUID already in that table with a fresh one.
///
/// # Safety
///
/// `context` is a live context with a UUID that is in no table, `mutex` an
/// initialized mutex that guards the table whose head `pfirst_uuid` points
/// at (a `struct obs_context_data **`), as the C asserts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_insert_uuid(
    context: Context,
    mutex: Mutex,
    pfirst_uuid: *mut c_void,
) {
    let (Some(context), Some(mutex), Some(table)) = (
        NonNull::new(context),
        NonNull::new(mutex),
        NonNull::new(pfirst_uuid),
    ) else {
        // The C asserts all three; a release build dereferences them.
        panic!("obs_context_data_insert_uuid: NULL context, mutex or table");
    };
    context_uuid::insert(&mut live(), context, mutex, table);
}

/// Same contract as C `obs_context_data_remove_uuid`: under `mutex`, take
/// the context out of the table at `puuid_head`; nothing for a NULL
/// context, a context without a UUID or a NULL table.
///
/// # Safety
///
/// `context` is NULL or a live context; one with a UUID is in the table at
/// `puuid_head` (or `puuid_head` is NULL), and `mutex` guards that table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_remove_uuid(
    context: Context,
    mutex: Mutex,
    puuid_head: *mut c_void,
) {
    context_uuid::remove(
        &mut live(),
        NonNull::new(context),
        NonNull::new(mutex),
        NonNull::new(puuid_head),
    );
}
