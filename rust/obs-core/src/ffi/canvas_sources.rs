//! The list of the sources of one canvas (#7702): a
//! [`Registry`](crate::context_registry::Registry) by name in the place of the
//! uthash table `canvas->sources`, under the canvas's own recursive mutex.
//!
//! - **Membership.** `source->listed_in` is the canvas whose list a source is
//!   in. The rule for it is next to the field in `libobs/obs-internal.h`: while
//!   it is set, the canvas is not freed. [`CanvasSources::insert`] and
//!   [`CanvasSources::remove`] are the only code that writes it.
//! - **Order.** A renamed source keeps its place. The C took it out of the table
//!   and added it again, as the newest.
//! - **Warnings.** The log handler is code of another module, so [`Duplicate`]
//!   and [`RenameDuplicate`] are handed out, to be logged after the unlock.
//! - **A canvas without references.** A source may leave its list while it is
//!   being destroyed: [`leave_dying`], and [`wait_for_leavers`] at the end of
//!   the destroy.
//!
//! # Why the destroy's wait ends
//!
//! It runs after the destroy took every source out, so nobody can become a
//! leaver any more. A thread that is one needs the canvas's mutex, a link mutex
//! and the leaf lock of the name hints, and runs no code of another module. The
//! destroying thread holds none of the three, so it is not waiting for itself:
//! - the mutex: every callback that runs under it is in
//!   `obs_canvas_enum_scenes()`, which holds a reference on the canvas until
//!   after the unlock. Debug builds check it ([`hold`]);
//! - it is not a leaver itself: no callback runs in one.
use crate::context_registry::Place;
use crate::ffi::context_registry::{Held, pthread_mutex_t};
use crate::ffi::context_setname::{self, RenameDuplicate, obs_context_names};
use crate::ffi::context_table_names::{self, Duplicate};
use core::ffi::{c_char, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};
use obs_util::ffi::tsan;

/// `obs_canvas_t *`, opaque here.
pub type Canvas = NonNull<c_void>;
/// `obs_source_t *`, opaque here: also the address of its context.
pub type Source = NonNull<c_void>;

/// `struct obs_canvas_sources_slot`.
#[repr(C)]
struct Slot {
    state: *mut *mut c_void,
    mutex: *mut pthread_mutex_t,
    leavers: *mut u32,
}

/// `struct obs_canvas_sources_entry`.
#[repr(C)]
struct Entry {
    listed_in: *mut *mut c_void,
    canvas: *const *mut c_void,
    link_mutex: *mut pthread_mutex_t,
}

unsafe extern "C" {
    fn obs_canvas_sources_slot(canvas: *mut c_void, slot: *mut Slot);
    fn obs_canvas_sources_entry(source: *mut c_void, entry: *mut Entry);
    fn obs_context_registry_lock(mutex: *mut pthread_mutex_t);
    fn obs_context_registry_unlock(mutex: *mut pthread_mutex_t);
}

fn slot(canvas: Canvas) -> Slot {
    let mut slot = Slot {
        state: ptr::null_mut(),
        mutex: ptr::null_mut(),
        leavers: ptr::null_mut(),
    };
    // SAFETY: every caller passes a canvas that is not freed; the adapter only
    // takes the addresses of its fields.
    unsafe { obs_canvas_sources_slot(canvas.as_ptr(), &mut slot) };
    slot
}

fn entry(source: Source) -> Entry {
    let mut entry = Entry {
        listed_in: ptr::null_mut(),
        canvas: ptr::null(),
        link_mutex: ptr::null_mut(),
    };
    // SAFETY: as in `slot`, for a live source.
    unsafe { obs_canvas_sources_entry(source.as_ptr(), &mut entry) };
    entry
}

/// A C mutex this thread holds until the value is dropped.
struct Guard(*mut pthread_mutex_t);

impl Guard {
    /// # Safety
    /// The mutex is initialized, and stays so until the result is dropped.
    unsafe fn lock(mutex: *mut pthread_mutex_t) -> Self {
        // SAFETY: by contract.
        unsafe { obs_context_registry_lock(mutex) };
        Self(mutex)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: locked by `lock` on this thread.
        unsafe { obs_context_registry_unlock(self.0) }
    }
}

/// This thread holds the mutex of a canvas's list, for the check in
/// [`wait_for_leavers`]. It records something in debug builds only.
pub struct Holding(#[cfg(debug_assertions)] Canvas);

#[cfg(debug_assertions)]
thread_local! {
    static HELD: core::cell::RefCell<Vec<Canvas>> = const { core::cell::RefCell::new(Vec::new()) };
}

/// Note that this thread holds the mutex of the list of `canvas` until the
/// result is dropped.
pub fn hold(canvas: Canvas) -> Holding {
    #[cfg(debug_assertions)]
    {
        HELD.with_borrow_mut(|held| held.push(canvas));
        Holding(canvas)
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = canvas;
        Holding()
    }
}

#[cfg(debug_assertions)]
impl Drop for Holding {
    fn drop(&mut self) {
        HELD.with_borrow_mut(|held| {
            if let Some(at) = held.iter().rposition(|canvas| *canvas == self.0) {
                held.remove(at);
            }
        });
    }
}

#[cfg(debug_assertions)]
fn is_held(canvas: Canvas) -> bool {
    HELD.with_borrow(|held| held.contains(&canvas))
}

/// The list of a canvas whose mutex the caller holds.
///
/// # Safety
/// This thread holds `canvas->sources_mutex` for as long as it uses the result.
pub unsafe fn held(canvas: Canvas) -> Held {
    // SAFETY: by contract.
    unsafe { Held::from_state(slot(canvas).state) }
}

/// The list of one canvas, locked until dropped.
pub struct CanvasSources {
    canvas: Canvas,
    list: Held,
    _holding: Holding,
    /// Last: it unlocks.
    _guard: Guard,
}

impl CanvasSources {
    /// # Safety
    /// The canvas is not freed before the result is dropped: the caller has a
    /// reference on it, destroys it, or is one of its leavers.
    pub unsafe fn lock(canvas: Canvas) -> Self {
        let Slot { state, mutex, .. } = slot(canvas);
        // SAFETY: the mutex of a canvas that is not freed. The registry is used
        // only as long as the guard lives.
        let (guard, list) = unsafe { (Guard::lock(mutex), Held::from_state(state)) };
        Self {
            canvas,
            list,
            _holding: hold(canvas),
            _guard: guard,
        }
    }

    /// The source listed at `place` or after it. It has no reference of its own.
    pub fn at(&self, place: Place) -> Option<(Place, Source)> {
        self.list.at(place)
    }

    /// Whether the source is in this list.
    ///
    /// # Safety
    /// `source` is alive.
    pub unsafe fn lists(&self, source: Source) -> bool {
        // SAFETY: a field of a live source, which nobody changes to or from
        // this canvas without the mutex held here.
        unsafe { AtomicList::of(source).load() == self.canvas.as_ptr() }
    }

    /// Add `source` as the newest one. A name that is taken here is replaced by a
    /// free one; log the result after the unlock.
    ///
    /// # Safety
    /// `source` is alive and in no canvas's list.
    #[must_use = "log it after the unlock"]
    pub unsafe fn insert(&self, source: Source) -> Option<Duplicate> {
        // SAFETY: by contract; the list is locked.
        let duplicate =
            unsafe { context_table_names::insert_in_registry(&self.list, source.cast()) };
        // SAFETY: by contract.
        unsafe { self.set_listed(source, self.canvas.as_ptr()) };
        duplicate
    }

    /// Take `source` out: false when it is not in this list. From then on the
    /// source can be freed, unless the caller has a reference.
    ///
    /// # Safety
    /// `source` is alive.
    pub unsafe fn remove(&self, source: Source) -> bool {
        // SAFETY: by contract.
        if !unsafe { self.lists(source) } {
            return false;
        }
        self.list.remove(source);
        context_table_names::forget_hints(&self.list);
        // SAFETY: a source that another thread destroys is freed only after
        // that thread saw this, under the link mutex.
        unsafe { self.set_listed(source, ptr::null_mut()) };
        true
    }

    /// Rename `source` in its place, or `None` when it is not in this list. A
    /// name that is taken here is replaced by a free one; log that after the
    /// unlock.
    ///
    /// # Safety
    /// `source` is alive; `name` is NULL or NUL-terminated.
    #[must_use = "log the duplicate after the unlock"]
    pub unsafe fn rename(
        &self,
        source: Source,
        name: *const c_char,
    ) -> Option<(obs_context_names, Option<RenameDuplicate>)> {
        // SAFETY: by contract; the list is locked and the source is in it.
        unsafe {
            self.lists(source)
                .then(|| context_setname::setname_in_registry(&self.list, source.cast(), name))
        }
    }

    /// # Safety
    /// `source` is alive.
    unsafe fn set_listed(&self, source: Source, canvas: *mut c_void) {
        // SAFETY: by contract; both mutexes are held for the write.
        unsafe {
            let _link = Guard::lock(entry(source).link_mutex);
            AtomicList::of(source).store(canvas);
        }
    }
}

/// `source->listed_in`. [`CanvasSources::lists`] reads it while another canvas's
/// list may write it: the source can be in that one. So the accesses are atomic.
/// The mutexes order everything else.
struct AtomicList<'a>(&'a core::sync::atomic::AtomicPtr<c_void>);

impl AtomicList<'_> {
    /// # Safety
    /// `source` is alive while the result is used.
    unsafe fn of(source: Source) -> Self {
        // SAFETY: a pointer field of a live source that only this module uses.
        Self(unsafe { core::sync::atomic::AtomicPtr::from_ptr(entry(source).listed_in) })
    }

    fn load(&self) -> *mut c_void {
        self.0.load(Relaxed)
    }

    fn store(&self, canvas: *mut c_void) {
        self.0.store(canvas, Relaxed);
    }
}

/// A place among the leavers of a canvas, which is not freed before the value
/// is dropped.
struct Leaver<'a>(&'a AtomicU32);

impl Drop for Leaver<'_> {
    fn drop(&mut self) {
        // TSan does not see the Rust atomics.
        tsan::release(self.0);
        // The last use of the canvas.
        self.0.fetch_sub(1, Release);
    }
}

/// Take `source` out of the list of a canvas that has no reference left.
/// `held` runs under the list's lock when the source was in it, and must call
/// nothing outside libobs; its result is returned. `None` when the source is not
/// in the list (any more).
///
/// # Safety
/// `source` is alive, and `weak` is NULL or a control that the caller holds a
/// weak reference on.
pub unsafe fn leave_dying<R>(
    source: Source,
    weak: *mut c_void,
    held: impl FnOnce(Canvas) -> R,
) -> Option<R> {
    let entry = entry(source);
    // SAFETY: a live source. Its `listed_in` is set, so the canvas is not freed
    // before the link mutex is given back (the field's rule), and then not
    // before the leaver is done.
    let (canvas, _leaver) = unsafe {
        let _link = Guard::lock(entry.link_mutex);
        // The source may have moved to another canvas since the caller read it.
        if weak.is_null() || *entry.canvas != weak {
            return None;
        }
        let canvas = NonNull::new(AtomicList::of(source).load())?;
        let leavers = AtomicU32::from_ptr(slot(canvas).leavers);
        leavers.fetch_add(1, Relaxed);
        (canvas, Leaver(leavers))
    };
    // SAFETY: this thread is a leaver of the canvas. The lock goes first.
    unsafe {
        let list = CanvasSources::lock(canvas);
        list.lists(source).then(|| {
            let result = held(canvas);
            list.remove(source);
            result
        })
    }
}

/// Wait until every leaver of `canvas` is done. The canvas's list was emptied
/// before, so no thread can become one (see the module's text).
///
/// # Safety
/// The caller destroys the canvas, which is not freed yet, and does not hold the
/// list's mutex.
pub unsafe fn wait_for_leavers(canvas: Canvas) {
    #[cfg(debug_assertions)]
    assert!(
        !is_held(canvas),
        "a canvas is destroyed by a thread that has its list locked"
    );
    // SAFETY: a field of a canvas that is not freed, which only this module
    // uses.
    let leavers = unsafe { AtomicU32::from_ptr(slot(canvas).leavers) };
    // A few instructions of another thread, so there is nothing to sleep on.
    while leavers.load(Acquire) != 0 {
        std::thread::yield_now();
    }
    tsan::acquire(leavers);
}
