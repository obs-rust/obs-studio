//! C ABI for `libobs/obs-context-uuid.c.h` (#6394).
//!
//! The two functions are private (`obs-internal.h`): source init and
//! destroy and canvas create and destroy call them inside libobs, so the
//! shims stay hidden (`libobs/cmake/rust-hidden.d`). The private
//! `struct obs_context_data` fields, the uthash table operations, the mutex
//! calls, the warning and the UUID's replacement stay behind the thin C
//! adapters in `libobs/obs-context-uuid-fields.c.h`; Rust mirrors no C struct
//! layout. A table is the address of its head, passed through as given.

use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::context_uuid::{self, UuidHost};
use crate::ffi::context_registry::Held;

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
    fn obs_context_uuid_get(context: *const obs_context_data) -> *const c_char;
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
    /// The registry that the table of this call is now (#7702). It is only
    /// used where the hash table is: under the table's mutex.
    registry: Option<Held>,
}

/// `context->uuid`, or an empty name for NULL.
///
/// # Safety
/// `context` is alive, and its UUID is not replaced while the result is used.
unsafe fn uuid<'a>(context: NonNull<obs_context_data>) -> &'a [u8] {
    // SAFETY: by contract; the UUID is NULL or NUL-terminated.
    unsafe {
        let uuid = obs_context_uuid_get(context.as_ptr());
        if uuid.is_null() {
            b""
        } else {
            CStr::from_ptr(uuid).to_bytes()
        }
    }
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
        !unsafe { obs_context_uuid_get(context.as_ptr()) }.is_null()
    }
    fn taken(&mut self, table: Self::Table, context: Self::Context) -> bool {
        match &self.registry {
            Some(sources) => sources.find(unsafe { uuid(context) }).is_some(),
            None => unsafe { obs_context_uuid_taken(table.as_ptr(), context.as_ptr()) },
        }
    }
    fn warn_duplicate(&mut self, context: Self::Context) {
        unsafe { obs_context_uuid_warn_duplicate(context.as_ptr()) }
    }
    fn regenerate(&mut self, context: Self::Context) {
        unsafe { obs_context_uuid_regenerate(context.as_ptr()) }
    }
    fn add(&mut self, table: Self::Table, context: Self::Context) {
        match &self.registry {
            Some(sources) => sources.insert(context.cast(), unsafe { uuid(context) }),
            None => unsafe { obs_context_uuid_add(table.as_ptr(), context.as_ptr()) },
        }
    }
    fn delete(&mut self, table: Self::Table, context: Self::Context) {
        match &self.registry {
            Some(sources) => sources.remove(context.cast()),
            None => unsafe { obs_context_uuid_delete(table.as_ptr(), context.as_ptr()) },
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
    // SAFETY: by contract; `insert` uses the table under `mutex`.
    let mut host = unsafe { live(Some(table)) };
    context_uuid::insert(&mut host, context, mutex, table);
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
    let table = NonNull::new(puuid_head);
    // SAFETY: by contract; `remove` uses the table under `mutex`.
    let mut host = unsafe { live(table) };
    context_uuid::remove(&mut host, NonNull::new(context), NonNull::new(mutex), table);
}
