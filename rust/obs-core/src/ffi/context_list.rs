//! C ABI for `libobs/obs-context-list.c.h` (#6387).
//!
//! The three functions are private (`obs-internal.h`): encoders, outputs,
//! services and the deferred source destroy call them inside libobs, so the
//! shims stay hidden (`libobs/cmake/rust-hidden.d`). The private
//! `struct obs_context_data` fields and the list mutex stay behind the thin C
//! adapters in `libobs/obs-context-list-fields.c.h`; Rust mirrors no C struct
//! layout. A slot is the address of a `struct obs_context_data *` (a list
//! head or an entry's `next`), read and written as a pointer.

use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::{self, NonNull};

use crate::context_list::{self, ListHost};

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
type Slot = *mut Context;

unsafe extern "C" {
    fn obs_context_list_mutex(context: *const obs_context_data) -> Mutex;
    fn obs_context_list_set_mutex(context: Context, mutex: Mutex);
    fn obs_context_list_lock(mutex: Mutex);
    fn obs_context_list_unlock(mutex: Mutex);
    fn obs_context_list_prev_next(context: *const obs_context_data) -> Slot;
    fn obs_context_list_set_prev_next(context: Context, prev_next: Slot);
    fn obs_context_list_next_slot(context: Context) -> Slot;
}

fn raw<T>(value: Option<NonNull<T>>) -> *mut T {
    value.map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// The live C lists. Every handle is non-null: the caller's own context, a
/// mutex it was inserted under, or a slot of a list it is on.
struct Live<'a> {
    lists: PhantomData<&'a mut c_void>,
}

// SAFETY (every call below): the shims' callers pass live contexts, list
// heads and mutexes (the C's own contract); every slot and context read back
// is one of a list the caller's context is on, guarded by its mutex.
impl ListHost for Live<'_> {
    type Context = NonNull<obs_context_data>;
    type Mutex = NonNull<pthread_mutex_t>;
    type Slot = NonNull<Context>;

    fn mutex(&mut self, context: Self::Context) -> Option<Self::Mutex> {
        NonNull::new(unsafe { obs_context_list_mutex(context.as_ptr()) })
    }
    fn set_mutex(&mut self, context: Self::Context, mutex: Self::Mutex) {
        unsafe { obs_context_list_set_mutex(context.as_ptr(), mutex.as_ptr()) }
    }
    fn lock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_list_lock(mutex.as_ptr()) }
    }
    fn unlock(&mut self, mutex: Self::Mutex) {
        unsafe { obs_context_list_unlock(mutex.as_ptr()) }
    }
    fn prev_next(&mut self, context: Self::Context) -> Option<Self::Slot> {
        NonNull::new(unsafe { obs_context_list_prev_next(context.as_ptr()) })
    }
    fn set_prev_next(&mut self, context: Self::Context, slot: Option<Self::Slot>) {
        unsafe { obs_context_list_set_prev_next(context.as_ptr(), raw(slot)) }
    }
    fn set_next(&mut self, context: Self::Context, next: Option<Self::Context>) {
        let slot = self.next_slot(context);
        self.write(slot, next);
    }
    fn next_slot(&mut self, context: Self::Context) -> Self::Slot {
        let slot = unsafe { obs_context_list_next_slot(context.as_ptr()) };
        NonNull::new(slot).expect("&context->next is never NULL")
    }
    fn read(&mut self, slot: Self::Slot) -> Option<Self::Context> {
        NonNull::new(unsafe { slot.as_ptr().read() })
    }
    fn write(&mut self, slot: Self::Slot, context: Option<Self::Context>) {
        unsafe { slot.as_ptr().write(raw(context)) }
    }
}

fn live() -> Live<'static> {
    Live { lists: PhantomData }
}

/// Same contract as C `obs_context_data_insert`: store `mutex` in the
/// context, then under it link the context at the head `*pfirst`.
///
/// # Safety
///
/// `context` is a live context not on a list, `mutex` an initialized mutex
/// that guards the list whose head `pfirst` points at (a
/// `struct obs_context_data **`), as the C asserts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_insert(
    context: Context,
    mutex: Mutex,
    pfirst: *mut c_void,
) {
    let (Some(context), Some(mutex), Some(first)) = (
        NonNull::new(context),
        NonNull::new(mutex),
        NonNull::new(pfirst.cast::<Context>()),
    ) else {
        // The C asserts all three; a release build dereferences them.
        panic!("obs_context_data_insert: NULL context, mutex or list head");
    };
    context_list::insert(&mut live(), context, mutex, first);
}

/// Same contract as C `obs_context_data_remove`: unlink the context under
/// its list mutex; NULL or an unlinked context does nothing.
///
/// # Safety
///
/// `context` is NULL or a live context whose list, if any, is still live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_remove(context: Context) {
    if let Some(context) = NonNull::new(context) {
        context_list::remove(&mut live(), context);
    }
}

/// Same contract as C `obs_context_wait`: lock and unlock the list mutex the
/// context was inserted under, nothing when it never was.
///
/// # Safety
///
/// `context` is a live context; its list mutex, if any, is still
/// initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_wait(context: Context) {
    let context = NonNull::new(context).expect("obs_context_wait: NULL context");
    context_list::wait(&mut live(), context);
}
