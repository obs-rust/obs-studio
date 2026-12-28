//! The owner of a source's async video frames (#7690): the frame queue
//! (`async_frames`), the frame cache (`async_cache`), the current and
//! previous slots (`cur_async_frame`, `prev_async_frame`), the cache's key
//! (`async_cache_width`, `_height`, `_format`, `_full_range`, `_trc`) and
//! the references of the frames in them.
//!
//! The fields stay in `struct obs_source`, in their C layout and with no
//! copy here: the unchanged C tests write them on live sources ("C-stored"
//! in the ownership rules of `docs/rust-port/testing-policy.md`). This
//! module is what reads and writes them in the hybrid build.
//!
//! - [`AsyncFrames`] is the only way to the fields. [`AsyncFrames::lock`]
//!   takes the source's own `async_mutex` and dropping the value unlocks it;
//!   [`AsyncFrames::held`] is for a function whose C caller holds the mutex
//!   already.
//! - [`HeldFrame`] is a frame that was handed out, with one counted
//!   reference. Dropping it gives the frame back: it is destroyed if the
//!   cache let go of it in the meantime (a new size or convert type), or
//!   else its cache entry is free again. [`HeldFrame::into_raw`] and
//!   [`HeldFrame::from_raw`] carry it over the C API of
//!   `obs_source_get_frame()` and `obs_source_release_frame()`.
//!
//! `async_mutex` is recursive, and `async_tick()` holds it while a plugin's
//! `filter_video` runs. That filter may release a frame, which comes back
//! here on the same thread through a second [`AsyncFrames`]. So this type
//! never holds a Rust reference to a field or an element between two calls:
//! each method reads or writes through the raw address and is done.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_long, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, forget, size_of};
use core::ptr::{self, NonNull};
use core::sync::atomic::Ordering;

use obs_util::ffi::darray::{darray, darray_erase, darray_push_back, darray_resize};
use obs_util::platform::CLongAtomic;

use super::source_frame_copy_data::obs_source_frame;
use super::source_get_release_frame::Libobs;
pub use crate::async_tick::Slot;
use crate::get_release_frame;

/// `struct async_frame` (`obs-internal.h`): one entry of the cache, which
/// owns one reference to its frame.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CacheEntry {
    /// `frame`.
    pub frame: *mut obs_source_frame,
    /// `unused_count`: the frames cached since the entry was last used.
    pub unused_count: c_long,
    /// `used`.
    pub used: bool,
}

/// `struct obs_source_async_frames_fields` (`obs-internal.h`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Fields {
    /// `async_frames`, of `struct obs_source_frame *`.
    pub frames: *mut darray,
    /// `async_cache`, of [`CacheEntry`].
    pub cache: *mut darray,
    /// `cur_async_frame`.
    pub cur: *mut *mut obs_source_frame,
    /// `prev_async_frame`.
    pub prev: *mut *mut obs_source_frame,
    /// `async_cache_format`, an `enum video_format`.
    pub cache_format: *mut c_int,
    /// `async_cache_full_range`.
    pub cache_full_range: *mut bool,
    /// `async_cache_trc`.
    pub cache_trc: *mut u8,
    /// `async_cache_width`.
    pub cache_width: *mut u32,
    /// `async_cache_height`.
    pub cache_height: *mut u32,
}

use obs_util::lock_order::{self, Lock};

unsafe extern "C" {
    fn obs_source_async_frames_fields(source: *mut c_void, out: *mut Fields);
    fn obs_source_async_frames_lock(source: *mut c_void, out: *mut Fields);
    fn obs_source_async_frames_unlock(source: *mut c_void);
    fn obs_source_async_frames_create(
        format: c_int,
        width: u32,
        height: u32,
    ) -> *mut obs_source_frame;
    fn obs_source_async_frames_destroy(frame: *mut obs_source_frame);
    fn obs_source_async_frames_free_array(array: *mut darray);
    fn obs_source_async_frames_copy(dst: *mut obs_source_frame, src: *const obs_source_frame);
}

/// A live source, non-NULL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source(NonNull<c_void>);

impl Source {
    /// `None` for NULL.
    ///
    /// # Safety
    /// `source` is NULL or a source that outlives every use of the value.
    pub unsafe fn new(source: *mut c_void) -> Option<Self> {
        NonNull::new(source).map(Self)
    }
    /// The C pointer.
    pub fn as_ptr(self) -> *mut c_void {
        self.0.as_ptr()
    }
}

/// A live `struct obs_source_frame`, non-NULL. The value counts no
/// reference; the methods name what the C does with `frame->refs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame(NonNull<obs_source_frame>);

impl Frame {
    /// `None` for NULL.
    ///
    /// # Safety
    /// `frame` is NULL or a frame that outlives every use of the value.
    pub unsafe fn new(frame: *mut c_void) -> Option<Self> {
        NonNull::new(frame.cast()).map(Self)
    }
    /// The C pointer.
    pub fn as_ptr(self) -> *mut c_void {
        self.0.as_ptr().cast()
    }
    /// `frame->width`.
    pub fn width(self) -> u32 {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).width).read() }
    }
    /// `frame->height`.
    pub fn height(self) -> u32 {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).height).read() }
    }
    /// `frame->format`.
    pub fn format(self) -> c_int {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).format).read() }
    }
    /// `frame->full_range`.
    pub fn full_range(self) -> bool {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).full_range).read() }
    }
    /// `frame->trc`.
    pub fn trc(self) -> u8 {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).trc).read() }
    }
    /// `frame->timestamp`.
    pub fn timestamp(self) -> u64 {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw const (*self.0.as_ptr()).timestamp).read() }
    }
    /// `frame->format = format`, on a frame the caller has to itself.
    pub fn set_format(self, format: c_int) {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw mut (*self.0.as_ptr()).format).write(format) }
    }
    /// `frame->prev_frame = false`, under `async_mutex`.
    pub fn clear_prev_frame(self) {
        // SAFETY: a live frame (`new`).
        unsafe { (&raw mut (*self.0.as_ptr()).prev_frame).write(false) }
    }
    fn refs(&self) -> &CLongAtomic {
        // SAFETY: a live frame (`new`); `refs` is an aligned `volatile long`
        // that every side changes through the `os_atomic_*_long()` calls.
        unsafe { CLongAtomic::from_ptr(&raw mut (*self.0.as_ptr()).refs) }
    }
    /// `frame->refs = refs`, on a frame just created.
    pub fn set_refs(self, refs: c_long) {
        self.refs().store(refs, Ordering::SeqCst);
    }
    /// `os_atomic_inc_long(&frame->refs)`.
    pub fn add_ref(self) {
        self.refs().fetch_add(1, Ordering::SeqCst);
    }
    /// `os_atomic_dec_long(&frame->refs)`: the count left.
    ///
    /// # Safety
    /// The caller gives up a reference it has: later uses of the frame, by
    /// this or any copy of the value, rest on a reference that is left. This
    /// call frees nothing, so at 0 the caller still has to destroy the frame.
    pub unsafe fn drop_ref(self) -> c_long {
        self.refs().fetch_sub(1, Ordering::SeqCst).wrapping_sub(1)
    }
    /// `obs_source_frame_create(format, width, height)`: a zeroed frame
    /// (`refs` 0) and its planes, or `None` where the C gives NULL.
    pub fn create(format: c_int, width: u32, height: u32) -> Option<Self> {
        // SAFETY: allocates; takes any format and size.
        NonNull::new(unsafe { obs_source_async_frames_create(format, width, height) }).map(Self)
    }
    /// `obs_source_frame_destroy(frame)`.
    ///
    /// # Safety
    /// Nothing else refers to the frame: no reference is left but the
    /// caller's, and no queue, cache or slot is read for it again. No copy
    /// of this value is used afterwards.
    pub unsafe fn destroy(self) {
        // SAFETY: a live frame (`new`) that its last user gives up.
        unsafe { obs_source_async_frames_destroy(self.0.as_ptr()) }
    }
    /// `obs_source_frame_decref(frame)`: drops one reference and destroys
    /// the frame if it was the last. True if it did.
    ///
    /// # Safety
    /// The caller gives up a reference it has and uses no copy of this value
    /// afterwards on the strength of that reference. Whatever still refers
    /// to the frame has a reference of its own, or is not read for it again.
    pub unsafe fn release(self) -> bool {
        // SAFETY: the caller's reference; at 0 nothing else refers to it.
        unsafe {
            let last = self.drop_ref() == 0;
            if last {
                self.destroy();
            }
            last
        }
    }
    /// `obs_source_frame_copy(self, src)`.
    ///
    /// # Safety
    /// The planes of `self` were allocated for the size and the plane layout
    /// (convert type) of `src`, and no other thread uses `self` meanwhile.
    pub unsafe fn copy_from(self, src: Self) {
        // SAFETY: two live frames (`new`) with the same planes.
        unsafe { obs_source_async_frames_copy(self.0.as_ptr(), src.0.as_ptr()) }
    }
}

/// A source's async frames, for as long as this thread holds `async_mutex`.
#[derive(Debug)]
pub struct AsyncFrames {
    source: Source,
    fields: Fields,
    unlock: bool,
    /// The thread that locks the mutex unlocks it: neither `Send` nor `Sync`.
    thread: PhantomData<*mut ()>,
}

impl Drop for AsyncFrames {
    fn drop(&mut self) {
        if self.unlock {
            // SAFETY: a live source whose mutex `lock` took on this thread.
            unsafe { obs_source_async_frames_unlock(self.source.as_ptr()) };
            lock_order::unlocked(Lock::Async);
        }
    }
}

impl AsyncFrames {
    /// Takes `async_mutex` (recursive) until the value is dropped.
    pub fn lock(source: Source) -> Self {
        let mut fields = MaybeUninit::uninit();
        // SAFETY: a live source; the call writes every field of `fields`.
        let fields = unsafe {
            obs_source_async_frames_lock(source.as_ptr(), fields.as_mut_ptr());
            fields.assume_init()
        };
        lock_order::locked(Lock::Async);
        Self {
            source,
            fields,
            unlock: true,
            thread: PhantomData,
        }
    }

    /// The frames of a source whose `async_mutex` is not this value's to
    /// unlock.
    ///
    /// # Safety
    /// This thread holds `async_mutex` for as long as the value lives, or
    /// nothing else can reach the source (its destroy).
    pub unsafe fn held(source: Source) -> Self {
        let mut fields = MaybeUninit::uninit();
        // SAFETY: a live source; the call writes every field of `fields`.
        let fields = unsafe {
            obs_source_async_frames_fields(source.as_ptr(), fields.as_mut_ptr());
            fields.assume_init()
        };
        Self {
            source,
            fields,
            unlock: false,
            thread: PhantomData,
        }
    }

    /// The source.
    pub fn source(&self) -> Source {
        self.source
    }

    // SAFETY (every method below): `fields` holds the addresses of the live
    // source's fields, and this thread has them to itself until the value is
    // dropped (`lock`, `held`).

    /// The queued frames: `async_frames.num`.
    pub fn queued(&self) -> usize {
        // SAFETY: see above.
        unsafe { (*self.fields.frames).num }
    }

    /// `async_frames.array[index]`; `None` past the end.
    pub fn queued_frame(&self, index: usize) -> Option<Frame> {
        if index >= self.queued() {
            return None;
        }
        // SAFETY: see above; `index` is an element of the array.
        let frame = unsafe {
            let array = (*self.fields.frames).array.cast::<*mut obs_source_frame>();
            array.add(index).read()
        };
        NonNull::new(frame).map(Frame)
    }

    /// `da_push_back(async_frames, &frame)`: the queue takes over the frame.
    pub fn push(&self, frame: Frame) {
        let item = frame.0.as_ptr();
        // SAFETY: see above; the array's elements are frame pointers.
        unsafe {
            darray_push_back(
                size_of::<*mut obs_source_frame>(),
                self.fields.frames,
                (&raw const item).cast(),
            );
        }
    }

    /// `da_erase(async_frames, 0)`, if there is a frame.
    pub fn erase_front(&self) {
        if self.queued() != 0 {
            // SAFETY: see above; the array has an element 0.
            unsafe { darray_erase(size_of::<*mut obs_source_frame>(), self.fields.frames, 0) }
        }
    }

    /// `da_resize(async_frames, 0)`.
    pub fn clear_queue(&self) {
        // SAFETY: see above.
        unsafe { darray_resize(size_of::<*mut obs_source_frame>(), self.fields.frames, 0) }
    }

    /// The cache's entries: `async_cache.num`.
    pub fn cached(&self) -> usize {
        // SAFETY: see above.
        unsafe { (*self.fields.cache).num }
    }

    fn entry(&self, index: usize) -> Option<*mut CacheEntry> {
        // SAFETY: see above; `index` is an element of the array.
        (index < self.cached())
            .then(|| unsafe { (*self.fields.cache).array.cast::<CacheEntry>().add(index) })
    }

    /// `async_cache.array[index].frame`; `None` past the end.
    pub fn entry_frame(&self, index: usize) -> Option<Frame> {
        let entry = self.entry(index)?;
        // SAFETY: see above.
        NonNull::new(unsafe { (&raw const (*entry).frame).read() }).map(Frame)
    }

    /// `async_cache.array[index].used`; `false` past the end.
    pub fn entry_used(&self, index: usize) -> bool {
        // SAFETY: see above.
        self.entry(index)
            .is_some_and(|entry| unsafe { (&raw const (*entry).used).read() })
    }

    /// `async_cache.array[index].used = used`.
    pub fn set_entry_used(&self, index: usize, used: bool) {
        if let Some(entry) = self.entry(index) {
            // SAFETY: see above.
            unsafe { (&raw mut (*entry).used).write(used) }
        }
    }

    /// `async_cache.array[index].unused_count`; 0 past the end.
    pub fn entry_unused_count(&self, index: usize) -> c_long {
        // SAFETY: see above.
        self.entry(index).map_or(0, |entry| unsafe {
            (&raw const (*entry).unused_count).read()
        })
    }

    /// `async_cache.array[index].unused_count = count`.
    pub fn set_entry_unused_count(&self, index: usize, count: c_long) {
        if let Some(entry) = self.entry(index) {
            // SAFETY: see above.
            unsafe { (&raw mut (*entry).unused_count).write(count) }
        }
    }

    /// `da_push_back(async_cache, &entry)` of a used entry with count 0,
    /// which takes over one reference to `frame`.
    pub fn push_entry(&self, frame: Frame) {
        let entry = CacheEntry {
            frame: frame.0.as_ptr(),
            unused_count: 0,
            used: true,
        };
        // SAFETY: see above; the array's elements are entries.
        unsafe {
            darray_push_back(
                size_of::<CacheEntry>(),
                self.fields.cache,
                (&raw const entry).cast(),
            );
        }
    }

    /// `da_erase(async_cache, index)`, if there is such an entry.
    pub fn erase_entry(&self, index: usize) {
        if index < self.cached() {
            // SAFETY: see above; `index` is an element of the array.
            unsafe { darray_erase(size_of::<CacheEntry>(), self.fields.cache, index) }
        }
    }

    /// `da_resize(async_cache, 0)`.
    pub fn clear_cache(&self) {
        // SAFETY: see above.
        unsafe { darray_resize(size_of::<CacheEntry>(), self.fields.cache, 0) }
    }

    /// `da_free(async_cache)`, once every entry's reference is dropped.
    pub fn free_cache_array(&self) {
        // SAFETY: see above; the array came from `bmalloc()`.
        unsafe { obs_source_async_frames_free_array(self.fields.cache) }
    }

    /// `da_free(async_frames)`.
    pub fn free_queue_array(&self) {
        // SAFETY: see above; the array came from `bmalloc()`.
        unsafe { obs_source_async_frames_free_array(self.fields.frames) }
    }

    fn slot(&self, slot: Slot) -> *mut *mut obs_source_frame {
        match slot {
            Slot::Cur => self.fields.cur,
            Slot::Prev => self.fields.prev,
        }
    }

    /// The frame in `slot`.
    pub fn frame(&self, slot: Slot) -> Option<Frame> {
        // SAFETY: see above.
        NonNull::new(unsafe { self.slot(slot).read() }).map(Frame)
    }

    /// Stores `frame` in `slot`, NULL for `None`.
    pub fn set_frame(&self, slot: Slot, frame: Option<Frame>) {
        // SAFETY: see above.
        unsafe {
            self.slot(slot)
                .write(frame.map_or(ptr::null_mut(), |frame| frame.0.as_ptr()));
        }
    }

    /// `remove_async_frame(source, frame)`: the frame is not a previous one
    /// any more, and its cache entry, if it still has one, is free again.
    pub fn recycle(&self, frame: Frame) {
        frame.clear_prev_frame();
        let entry = (0..self.cached()).find(|&i| self.entry_frame(i) == Some(frame));
        if let Some(index) = entry {
            self.set_entry_used(index, false);
        }
    }

    /// `async_cache_width`.
    pub fn cache_width(&self) -> u32 {
        // SAFETY: see above.
        unsafe { self.fields.cache_width.read() }
    }
    /// `async_cache_height`.
    pub fn cache_height(&self) -> u32 {
        // SAFETY: see above.
        unsafe { self.fields.cache_height.read() }
    }
    /// `async_cache_format`.
    pub fn cache_format(&self) -> c_int {
        // SAFETY: see above.
        unsafe { self.fields.cache_format.read() }
    }
    /// `async_cache_full_range`.
    pub fn cache_full_range(&self) -> bool {
        // SAFETY: see above.
        unsafe { self.fields.cache_full_range.read() }
    }
    /// `async_cache_trc`.
    pub fn cache_trc(&self) -> u8 {
        // SAFETY: see above.
        unsafe { self.fields.cache_trc.read() }
    }
    /// `async_cache_width = width`.
    pub fn set_cache_width(&self, width: u32) {
        // SAFETY: see above.
        unsafe { self.fields.cache_width.write(width) }
    }
    /// `async_cache_height = height`.
    pub fn set_cache_height(&self, height: u32) {
        // SAFETY: see above.
        unsafe { self.fields.cache_height.write(height) }
    }
    /// `async_cache_format = format`.
    pub fn set_cache_format(&self, format: c_int) {
        // SAFETY: see above.
        unsafe { self.fields.cache_format.write(format) }
    }
    /// `async_cache_full_range = full_range`.
    pub fn set_cache_full_range(&self, full_range: bool) {
        // SAFETY: see above.
        unsafe { self.fields.cache_full_range.write(full_range) }
    }
    /// `async_cache_trc = trc`.
    pub fn set_cache_trc(&self, trc: u8) {
        // SAFETY: see above.
        unsafe { self.fields.cache_trc.write(trc) }
    }
}

/// A frame that `obs_source_get_frame()` handed out: one counted reference
/// to a frame of `source`. Dropping it is `obs_source_release_frame()`.
#[derive(Debug)]
pub struct HeldFrame {
    source: Source,
    frame: Frame,
}

impl HeldFrame {
    /// `obs_source_get_frame(source)`: takes the current frame out of its
    /// slot, with a reference of its own.
    pub fn take(source: Source) -> Option<Self> {
        let frame = get_release_frame::get_frame(&Libobs, Some(source))?;
        Some(Self { source, frame })
    }

    /// The frame, valid until the value is dropped.
    pub fn frame(&self) -> Frame {
        self.frame
    }

    /// The C pointer, with the reference: the caller gives it back with
    /// `obs_source_release_frame()` or [`HeldFrame::from_raw`].
    pub fn into_raw(self) -> *mut c_void {
        let frame = self.frame.as_ptr();
        forget(self);
        frame
    }

    /// The frame a caller of `obs_source_get_frame()` gives back.
    ///
    /// # Safety
    /// The caller has a reference to `frame`, which this value takes over.
    pub unsafe fn from_raw(source: Source, frame: Frame) -> Self {
        Self { source, frame }
    }
}

impl Drop for HeldFrame {
    fn drop(&mut self) {
        get_release_frame::release_frame(&Libobs, Some(self.source), Some(self.frame));
    }
}
