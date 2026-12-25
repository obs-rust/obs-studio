//! The registries of the live core (#7702) and the C ABI of the context list
//! functions they replace: `libobs/obs-context-list.c.h` (#6387),
//! `libobs/obs-enum-contexts.c.h` and `libobs/obs-registry-by-name.c.h` are the
//! originals.
//!
//! - **State.** `struct obs_core_data` has one slot per type. The first insert
//!   allocates the [`Registry`], and the remove that empties it frees it, so
//!   shutdown has nothing to free. A NULL slot is a core without objects of
//!   that type.
//! - **Lock.** The type's existing C mutex (`outputs_mutex`, ...), because live
//!   C still locks it. It is recursive: a callback may re-enter. So the registry
//!   is only borrowed inside [`Lock::read`] and [`Lock::write`], and nothing
//!   they run calls out of this module.
//! - **Mirror.** `context.next` and `context.prev_next` are written with every
//!   change, for the C tests that read them. The list heads in
//!   `struct obs_core_data` are not written.
//! - **References.** [`Strong`] is the only way an object leaves this module,
//!   except for the walks of live C under the lock
//!   (`obs_context_registry_first()` and `_next()`).
use crate::context_registry::Registry;
use crate::control_block::CoreCheck;
use crate::ffi::control_block;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

/// Opaque `struct obs_context_data`, the first member of every object.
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

/// `struct obs_context_links`: where one context keeps what a registry reads
/// or writes.
#[repr(C)]
struct Links {
    mutex: *mut Mutex,
    next: *mut Context,
    prev_next: *mut *mut Context,
    name: *const *mut c_char,
    private: *const bool,
    kind: c_int,
}

/// `struct obs_context_registry_slot`: one type's registry and its mutex.
#[repr(C)]
struct Slot {
    state: *mut *mut c_void,
    mutex: Mutex,
}

unsafe extern "C" {
    fn obs_context_registry_links(context: Context, links: *mut Links);
    fn obs_context_registry_slot(kind: c_int, slot: *mut Slot);
    fn obs_context_registry_lock(mutex: Mutex);
    fn obs_context_registry_unlock(mutex: Mutex);
}

/// The types that have a registry, by their `enum obs_obj_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Kind {
    Output = 2,
    Encoder = 3,
    Service = 4,
}

impl Kind {
    fn of(kind: c_int) -> Option<Self> {
        [Self::Output, Self::Encoder, Self::Service]
            .into_iter()
            .find(|known| *known as c_int == kind)
    }
}

/// A listed object. Only [`Lock::strong`] makes something of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Listed(NonNull<obs_context_data>);

type Objects = Registry<Listed>;

/// The registry of one type, locked by its C mutex until dropped.
struct Lock {
    mutex: Mutex,
    state: *mut *mut c_void,
}

impl Lock {
    /// # Safety
    /// The core is initialized.
    unsafe fn new(kind: Kind) -> Self {
        let mut slot = Slot {
            state: ptr::null_mut(),
            mutex: ptr::null_mut(),
        };
        // SAFETY: the adapter fills the slot of the live core, whose mutex is
        // initialized by contract.
        unsafe {
            obs_context_registry_slot(kind as c_int, &mut slot);
            obs_context_registry_lock(slot.mutex);
        }
        Self {
            mutex: slot.mutex,
            state: slot.state,
        }
    }

    /// Borrow the registry. `read` must not call out of this module: the mutex
    /// is recursive and does not stop this thread.
    fn read<R>(&self, read: impl FnOnce(&Objects) -> R) -> Option<R> {
        // SAFETY: the slot holds NULL or the box that `write` stored. The mutex
        // keeps other threads out, and the closure does not re-enter.
        unsafe { (*self.state).cast::<Objects>().as_ref() }.map(read)
    }

    /// As [`Self::read`], for a change. Allocates the registry when there is
    /// none and frees it when the change leaves it empty.
    fn write<R>(&self, write: impl FnOnce(&mut Objects) -> R) -> R {
        // SAFETY: as in `read`. The slot is NULL again before the box is freed.
        unsafe {
            if (*self.state).is_null() {
                *self.state = Box::into_raw(Box::<Objects>::default()).cast();
            }
            let objects: *mut Objects = (*self.state).cast();
            let result = write(&mut *objects);
            if (*objects).is_empty() {
                *self.state = ptr::null_mut();
                drop(Box::from_raw(objects));
            }
            result
        }
    }

    /// The first of `objects` that still has a reference, with one more.
    fn strong(objects: impl Iterator<Item = Listed>) -> impl Iterator<Item = Strong> {
        objects.filter_map(|Listed(context)| {
            // SAFETY: a listed object is alive: its destroy takes it out under
            // the mutex that the caller holds before it frees the object.
            NonNull::new(unsafe { control_block::get_ref(context.as_ptr().cast()) }).map(Strong)
        })
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: locked by `new` on this thread.
        unsafe { obs_context_registry_unlock(self.mutex) }
    }
}

/// A strong reference to an output, an encoder or a service, given back when
/// dropped. That can destroy the object, so never drop one under a [`Lock`].
pub struct Strong(NonNull<c_void>);

impl Strong {
    pub fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    /// Hand the reference to the caller of a C export.
    fn into_raw(self) -> *mut c_void {
        core::mem::ManuallyDrop::new(self).as_ptr()
    }
}

impl Drop for Strong {
    fn drop(&mut self) {
        // SAFETY: this is the reference that `get_ref` took. None of the three
        // types checks the core on a release.
        unsafe { control_block::release(self.as_ptr(), CoreCheck::None, c"") }
    }
}

/// Every object of `kind` that still has a reference, newest first.
///
/// # Safety
/// The core is initialized.
pub unsafe fn snapshot(kind: Kind) -> Vec<Strong> {
    // SAFETY: by contract.
    let lock = unsafe { Lock::new(kind) };
    lock.read(|objects| Lock::strong(objects.iter()).collect())
        .unwrap_or_default()
}

/// Run `run` with the registry of `kind` locked, as C runs an enumeration
/// callback.
///
/// # Safety
/// The core is initialized.
pub unsafe fn locked<R>(kind: Kind, run: impl FnOnce() -> R) -> R {
    // SAFETY: by contract.
    let _lock = unsafe { Lock::new(kind) };
    run()
}

/// A new strong reference to the newest object of `kind` called `name`, for the
/// caller of a C export; NULL when there is none.
///
/// # Safety
/// The core is initialized.
pub unsafe fn by_name(kind: Kind, name: Option<&CStr>) -> *mut c_void {
    // SAFETY: by contract.
    let lock = unsafe { Lock::new(kind) };
    name.and_then(|name| lock.read(|objects| Lock::strong(objects.named(name.to_bytes())).next()))
        .flatten()
        .map_or(ptr::null_mut(), Strong::into_raw)
}

fn links(context: NonNull<obs_context_data>) -> Links {
    let mut links = Links {
        mutex: ptr::null_mut(),
        next: ptr::null_mut(),
        prev_next: ptr::null_mut(),
        name: ptr::null(),
        private: ptr::null(),
        kind: 0,
    };
    // SAFETY: every caller passes a live context; the adapter only takes the
    // addresses of its fields and reads its type.
    unsafe { obs_context_registry_links(context.as_ptr(), &mut links) };
    links
}

impl Links {
    /// `context.prev_next`, atomically: a remove asks for it without the lock,
    /// while a neighbour's insert or remove writes it.
    fn slot(&self) -> &AtomicPtr<Context> {
        // SAFETY: a pointer field of a live context, which only this module
        // writes.
        unsafe { AtomicPtr::from_ptr(self.prev_next) }
    }

    /// The name that finds the object: none for a private one.
    ///
    /// # Safety
    /// Nothing changes the name while the result is used.
    unsafe fn public_name(&self) -> Option<&[u8]> {
        // SAFETY: fields of a live context; the name is NULL or NUL-terminated.
        unsafe {
            (!*self.private && !(*self.name).is_null())
                .then(|| CStr::from_ptr(*self.name).to_bytes())
        }
    }
}

/// The type of a listed context. `prev_next` is a mirror, but C also reads it
/// first and without the lock, so that a context in no list takes no lock.
fn listed(links: &Links) -> Option<Kind> {
    (!links.slot().load(Relaxed).is_null())
        .then(|| Kind::of(links.kind))
        .flatten()
}

/// Change the name of `context` with `set` and return its result. If the context
/// is in a registry, that happens under the registry's lock, so that no lookup
/// sees the old key or a name that is being replaced.
///
/// # Safety
/// `context` is alive, and `set` changes nothing but its name.
pub unsafe fn rename<R>(context: NonNull<obs_context_data>, set: impl FnOnce() -> R) -> R {
    let links = links(context);
    let Some(kind) = listed(&links) else {
        return set();
    };
    // SAFETY: a listed context belongs to the live core.
    let lock = unsafe { Lock::new(kind) };
    let result = set();
    // SAFETY: a rename of a listed object needs the lock held here.
    let name = unsafe { links.public_name() };
    lock.write(|objects| objects.rename(Listed(context), name));
    result
}

/// Same contract as C `obs_context_data_insert`: store `mutex` in the context
/// and make it the newest object of its type.
///
/// # Safety
/// `context` is a live output, encoder or service context that is not listed,
/// `mutex` is the mutex of its type and `pfirst` is the address of its list
/// head in the live core.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_insert(
    context: Context,
    mutex: Mutex,
    pfirst: *mut c_void,
) {
    let (Some(context), false, false) = (NonNull::new(context), mutex.is_null(), pfirst.is_null())
    else {
        // The C asserts all three; a release build dereferences them.
        panic!("obs_context_data_insert: NULL context, mutex or list head");
    };
    let own = links(context);
    let Some(kind) = Kind::of(own.kind) else {
        panic!("obs_context_data_insert: no registry for this type");
    };
    // SAFETY: fields of live contexts. The mirror is written under the lock,
    // and a listed neighbour is alive while it is held.
    unsafe {
        *own.mutex = mutex;
        let lock = Lock::new(kind);
        let older = lock.write(|objects| objects.insert(Listed(context), own.public_name()));
        *own.next = older.map_or(ptr::null_mut(), |Listed(older)| older.as_ptr());
        own.slot().store(pfirst.cast(), Relaxed);
        if let Some(Listed(older)) = older {
            links(older).slot().store(own.next, Relaxed);
        }
    }
}

/// Same contract as C `obs_context_data_remove`: take the context out of its
/// registry; nothing for NULL or a context that is not listed.
///
/// # Safety
/// `context` is NULL or a live context; a listed one belongs to the live core.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_data_remove(context: Context) {
    let Some(context) = NonNull::new(context) else {
        return;
    };
    let own = links(context);
    let Some(kind) = listed(&own) else {
        return;
    };
    // SAFETY: as in the insert.
    unsafe {
        let lock = Lock::new(kind);
        let Some(beside) = lock.write(|objects| objects.remove(Listed(context))) else {
            return;
        };
        let slot = own.slot().load(Relaxed);
        if let Some(Listed(newer)) = beside.newer {
            *links(newer).next = beside
                .older
                .map_or(ptr::null_mut(), |Listed(older)| older.as_ptr());
        }
        if let Some(Listed(older)) = beside.older {
            links(older).slot().store(slot, Relaxed);
        }
        own.slot().store(ptr::null_mut(), Relaxed);
    }
}

/// Same contract as C `obs_context_wait`: lock and unlock the mutex the context
/// was inserted under, nothing when it never was. Sources call it too.
///
/// # Safety
/// `context` is a live context; its mutex, if any, is still initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_wait(context: Context) {
    let context = NonNull::new(context).expect("obs_context_wait: NULL context");
    // SAFETY: by contract.
    unsafe {
        let mutex = *links(context).mutex;
        if !mutex.is_null() {
            obs_context_registry_lock(mutex);
            obs_context_registry_unlock(mutex);
        }
    }
}

/// The newest object of a type, or NULL, for the walks that live C still does.
/// It has no reference of its own.
///
/// # Safety
/// The core is initialized, and the caller holds the mutex of the type for as
/// long as it uses the result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_registry_first(kind: c_int) -> Context {
    let Some(kind) = Kind::of(kind) else {
        return ptr::null_mut();
    };
    // SAFETY: by contract.
    let lock = unsafe { Lock::new(kind) };
    lock.read(Registry::newest)
        .flatten()
        .map_or(ptr::null_mut(), |Listed(context)| context.as_ptr())
}

/// The next older object, or NULL for the oldest one and for a context that is
/// no longer listed.
///
/// # Safety
/// As [`obs_context_registry_first`]; `context` is alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_context_registry_next(context: Context) -> Context {
    let Some(context) = NonNull::new(context) else {
        return ptr::null_mut();
    };
    let Some(kind) = Kind::of(links(context).kind) else {
        return ptr::null_mut();
    };
    // SAFETY: by contract.
    let lock = unsafe { Lock::new(kind) };
    lock.read(|objects| objects.older_than(Listed(context)))
        .flatten()
        .map_or(ptr::null_mut(), |Listed(older)| older.as_ptr())
}
