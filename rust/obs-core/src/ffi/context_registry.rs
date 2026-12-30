//! The registries of the live core (#7702) and the C ABI of the context list
//! functions they replace: `libobs/obs-context-list.c.h` (#6387),
//! `libobs/obs-enum-contexts.c.h` and `libobs/obs-registry-by-name.c.h` are the
//! originals. The two registries of sources take the place of the uthash tables
//! `obs->data.sources` (by UUID) and `public_sources` (by name), and those of
//! canvases that of `canvases` and `named_canvases`.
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
//!   (`obs_context_registry_first()` and `_next()`), and for the sources and
//!   the canvases. Their shims lock and take references themselves, with
//!   [`Held`].
use crate::context_registry::{Place, Registry};
use crate::control_block::CoreCheck;
use crate::ffi::control_block;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Relaxed};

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
    fn obs_context_registry_of_table(table: *const c_void) -> c_int;
}

/// The registries: the types by their `enum obs_obj_type`, the public sources
/// and the named canvases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Kind {
    /// Every source, by UUID.
    Source = 1,
    Output = 2,
    Encoder = 3,
    Service = 4,
    /// Every canvas, by UUID.
    Canvas = 5,
    /// `OBS_CONTEXT_REGISTRY_PUBLIC_SOURCES`: the public sources that are in no
    /// canvas, by name.
    PublicSource = 100,
    /// `OBS_CONTEXT_REGISTRY_NAMED_CANVASES`: the canvases that are not private,
    /// by name.
    NamedCanvas = 101,
}

impl Kind {
    /// The registry with the C list functions that a type has.
    fn of(kind: c_int) -> Option<Self> {
        [Self::Output, Self::Encoder, Self::Service]
            .into_iter()
            .find(|known| *known as c_int == kind)
    }

    /// The registry that replaces the hash table whose head is at `table`;
    /// `None` for a table that is not the core's.
    ///
    /// # Safety
    /// The core is initialized.
    pub unsafe fn of_table(table: NonNull<c_void>) -> Option<Self> {
        // SAFETY: the adapter only compares addresses.
        let id = unsafe { obs_context_registry_of_table(table.as_ptr()) };
        [
            Self::Source,
            Self::PublicSource,
            Self::Canvas,
            Self::NamedCanvas,
        ]
        .into_iter()
        .find(|kind| *kind as c_int == id)
    }
}

/// A listed object. Only [`Lock::strong`] makes something of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Listed(NonNull<obs_context_data>);

type Objects = Registry<Listed>;

/// Where the next registry starts ([`Place::order`]): after every place that a
/// freed one had. A callback can remove every source and create one, and the
/// walk that called it goes on from its place.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A registry whose C mutex this thread holds. The shims of the sources lock it
/// themselves, so that they make the C's lock calls.
pub struct Held {
    state: *mut *mut c_void,
}

/// The registry of one type, locked by its C mutex until dropped.
struct Lock {
    mutex: Mutex,
    held: Held,
}

fn slot(kind: Kind) -> Slot {
    let mut slot = Slot {
        state: ptr::null_mut(),
        mutex: ptr::null_mut(),
    };
    // SAFETY: the adapter only takes addresses in the live core, which every
    // caller has by contract.
    unsafe { obs_context_registry_slot(kind as c_int, &mut slot) };
    slot
}

fn listed_as(handle: Listed) -> NonNull<c_void> {
    handle.0.cast()
}

impl Held {
    /// # Safety
    /// The core is initialized, and this thread holds the mutex of `kind` for as
    /// long as it uses the result.
    pub unsafe fn new(kind: Kind) -> Self {
        Self {
            state: slot(kind).state,
        }
    }

    /// The registry of one canvas's sources, which is no field of the core:
    /// `state` is the address of `canvas->sources_registry`.
    ///
    /// # Safety
    /// The canvas is alive, and this thread holds its `sources_mutex` for as
    /// long as it uses the result.
    pub unsafe fn of_canvas(state: NonNull<*mut c_void>) -> Self {
        Self {
            state: state.as_ptr(),
        }
    }

    /// The registry of [`Kind::of_table`].
    ///
    /// # Safety
    /// As [`Held::new`], for a table that has a registry.
    pub unsafe fn of_table(table: NonNull<c_void>) -> Option<Self> {
        // SAFETY: by contract.
        unsafe { Kind::of_table(table).map(|kind| Self::new(kind)) }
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
                let new = Objects::starting_at(Place::from_order(NEXT.load(Relaxed)));
                *self.state = Box::into_raw(Box::new(new)).cast();
            }
            let objects: *mut Objects = (*self.state).cast();
            let result = write(&mut *objects);
            if (*objects).is_empty() {
                *self.state = ptr::null_mut();
                NEXT.fetch_max((*objects).end().order(), Relaxed);
                drop(Box::from_raw(objects));
            }
            result
        }
    }

    /// The oldest object at `place` or after it. It has no reference of its own.
    pub fn at(&self, place: Place) -> Option<(Place, NonNull<c_void>)> {
        let (place, handle) = self.read(|objects| objects.at(place)).flatten()?;
        Some((place, listed_as(handle)))
    }

    /// The object called exactly `name`, without a reference of its own.
    pub fn find(&self, name: &[u8]) -> Option<NonNull<c_void>> {
        self.read(|objects| objects.named(name).next())
            .flatten()
            .map(listed_as)
    }

    pub fn contains(&self, context: NonNull<c_void>) -> bool {
        self.read(|objects| objects.contains(Listed(context.cast())))
            .unwrap_or(false)
    }

    /// Add `context` as the newest object.
    pub fn insert(&self, context: NonNull<c_void>, name: &[u8]) {
        self.write(|objects| objects.insert(Listed(context.cast()), Some(name)));
    }

    /// Change the name that finds `context`; nothing when it is not listed.
    pub fn rename(&self, context: NonNull<c_void>, name: Option<&[u8]>) {
        self.write(|objects| objects.rename(Listed(context.cast()), name));
    }

    /// Take `context` out; nothing when it is not listed.
    pub fn remove(&self, context: NonNull<c_void>) {
        self.write(|objects| objects.remove(Listed(context.cast())));
    }

    /// A key for the unique-name hints of this registry
    /// (`obs_context_name_deduplicate_table()`), which [`name_is_taken`] turns
    /// back into the registry.
    pub fn as_table(&self) -> *mut c_void {
        self.state.cast()
    }
}

/// Whether a registry has the name: the `exists` callback for
/// [`Held::as_table`].
///
/// # Safety
/// `table` is the [`Held::as_table`] of a registry whose mutex this thread
/// holds; `name` is NULL or NUL-terminated.
pub unsafe extern "C" fn name_is_taken(table: *mut c_void, name: *const c_char) -> bool {
    let held = Held {
        state: table.cast(),
    };
    // SAFETY: by contract.
    !name.is_null()
        && held
            .find(unsafe { CStr::from_ptr(name) }.to_bytes())
            .is_some()
}

impl Lock {
    /// # Safety
    /// The core is initialized.
    unsafe fn new(kind: Kind) -> Self {
        let Slot { state, mutex } = slot(kind);
        // SAFETY: the mutex of the live core is initialized by contract.
        unsafe { obs_context_registry_lock(mutex) };
        Self {
            mutex,
            held: Held { state },
        }
    }

    fn read<R>(&self, read: impl FnOnce(&Objects) -> R) -> Option<R> {
        self.held.read(read)
    }

    fn write<R>(&self, write: impl FnOnce(&mut Objects) -> R) -> R {
        self.held.write(write)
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

/// A strong reference to a source, given back when dropped, which can destroy
/// the source.
pub struct StrongSource(NonNull<c_void>);

impl StrongSource {
    /// `None` for a source whose last reference is gone.
    ///
    /// # Safety
    /// `source` is alive: it is listed, and this thread holds the mutex.
    pub unsafe fn new(source: NonNull<c_void>) -> Option<Self> {
        // SAFETY: by contract.
        NonNull::new(unsafe { control_block::get_ref(source.as_ptr()) }).map(Self)
    }
}

impl Drop for StrongSource {
    fn drop(&mut self) {
        // SAFETY: this is the reference that `get_ref` took. The walk that holds
        // it runs in a live core, so there is no shutdown to warn about.
        unsafe { control_block::release(self.0.as_ptr(), CoreCheck::None, c"") }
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

/// Whether `context` is in the registry of `kind`, read under its lock.
///
/// # Safety
/// The core is initialized.
pub unsafe fn contains(kind: Kind, context: NonNull<c_void>) -> bool {
    // SAFETY: by contract.
    unsafe { Lock::new(kind) }.held.contains(context)
}

/// The next object of a walk of live C, oldest first: the one at `*place` or
/// after it, with `*place` moved past it, or NULL at the end. The registry may
/// change between two calls. The result has no reference of its own.
///
/// # Safety
/// The core is initialized and `place` is valid.
unsafe fn walk(kind: Kind, place: *mut u64) -> Context {
    // SAFETY: by contract.
    let (lock, place) = unsafe { (Lock::new(kind), &mut *place) };
    match lock.held.at(Place::from_order(*place)) {
        Some((at, object)) => {
            *place = at.past().order();
            object.as_ptr().cast()
        }
        None => ptr::null_mut(),
    }
}

/// The walk over the canvases, private ones included unless `named_only`. Start
/// with `*place` 0; NULL is the end.
///
/// # Safety
/// As [`obs_source_registry_walk`], for the canvases and `canvases_mutex`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_list_walk(named_only: bool, place: *mut u64) -> Context {
    let kind = if named_only {
        Kind::NamedCanvas
    } else {
        Kind::Canvas
    };
    // SAFETY: by contract.
    unsafe { walk(kind, place) }
}

/// The walk over the sources at shutdown. Start with `*place` 0; NULL is the
/// end.
///
/// # Safety
/// The core is initialized and `place` is valid. The caller keeps the source
/// listed while it uses it: it holds `sources_mutex`, or no other thread
/// destroys sources.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_registry_walk(public_only: bool, place: *mut u64) -> Context {
    let kind = if public_only {
        Kind::PublicSource
    } else {
        Kind::Source
    };
    // SAFETY: by contract.
    unsafe { walk(kind, place) }
}
