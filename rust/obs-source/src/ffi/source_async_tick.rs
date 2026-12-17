//! C ABI for `libobs/obs-source-async-tick.c.h`: `async_tick()`, which
//! `obs_source_video_tick()` runs once a tick on the video thread for a
//! source with `OBS_SOURCE_ASYNC`, with its `filter_frame()` and
//! `get_closest_frame()` steps. `obs-source.c.h` declares it without
//! `EXPORT`, so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_tick`]) over the C-owned source: the
//! frame time, `async_mutex`, the fields, the queue, the frames' refs and
//! the calls (`remove_async_frame()`, `deinterlace_process_last_frame()`,
//! `filter_async_video()`, `set_async_texture_size()`) are one access each
//! through the adapters of `obs-source-async-tick-fields.c.h`. Like the C,
//! nothing checks the source: `obs_source_video_tick()` passes a live one.
//! Frame pointers cross as they are; nothing here reads a frame.
//!
//! Intentional difference from C (#7089): `last_frame_ts` is stored as a
//! relaxed 64-bit atomic through its address. The audio monitors read it on
//! the source's audio path with no lock (they hold `filter_mutex`, which
//! `async_tick()` takes under `async_mutex`), so the C's plain store was a
//! data race. The value and the order of the writes are the C's.

use core::ffi::{c_int, c_void};
use core::ptr::{NonNull, null_mut};
use core::sync::atomic::{AtomicU64, Ordering};

use crate::async_tick::{self, Host, Slot};

unsafe extern "C" {
    fn obs_source_async_tick_frame_time() -> u64;
    fn obs_source_async_tick_lock(source: *mut c_void);
    fn obs_source_async_tick_unlock(source: *mut c_void);
    fn obs_source_async_tick_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_async_tick_deinterlace_last_frame(source: *mut c_void, sys_time: u64);
    fn obs_source_async_tick_frame(source: *const c_void, slot: c_int) -> *mut c_void;
    fn obs_source_async_tick_set_frame(source: *mut c_void, slot: c_int, frame: *mut c_void);
    fn obs_source_async_tick_remove_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_tick_last_sys_timestamp(source: *const c_void) -> u64;
    fn obs_source_async_tick_set_last_sys_timestamp(source: *mut c_void, ts: u64);
    fn obs_source_async_tick_last_frame_ts(source: *const c_void) -> u64;
    fn obs_source_async_tick_last_frame_ts_ptr(source: *mut c_void) -> *mut u64;
    fn obs_source_async_tick_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_tick_queued(source: *const c_void) -> usize;
    fn obs_source_async_tick_queued_frame(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_tick_erase_front(source: *mut c_void);
    fn obs_source_async_tick_count_queue(source: *mut c_void, queued: usize, dropped: usize);
    fn obs_source_async_tick_timestamp(frame: *const c_void) -> u64;
    fn obs_source_async_tick_add_ref(frame: *mut c_void);
    fn obs_source_async_tick_drop_ref(frame: *mut c_void);
    fn obs_source_async_tick_filter(source: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_async_tick_set_texture_size(source: *mut c_void, frame: *const c_void) -> bool;
    fn obs_source_async_tick_set_update_texture(source: *mut c_void, update: bool);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A non-null frame, passed on as it is.
#[derive(Clone, Copy)]
struct Frame(NonNull<c_void>);

fn frame(ptr: *mut c_void) -> Option<Frame> {
    NonNull::new(ptr).map(Frame)
}

fn ptr(frame: Option<Frame>) -> *mut c_void {
    frame.map_or(null_mut(), |f| f.0.as_ptr())
}

/// The adapters' slot numbers.
const fn slot(slot: Slot) -> c_int {
    match slot {
        Slot::Cur => 0,
        Slot::Prev => 1,
    }
}

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source, a
// frame one the source held when the core read it, and an index below the
// count read before, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    fn frame_time(&self) -> u64 {
        // SAFETY: libobs is up while a source ticks.
        unsafe { obs_source_async_tick_frame_time() }
    }
    fn lock(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_lock(source.0) }
    }
    fn unlock(&self, source: Source) {
        // SAFETY: a live source whose mutex this thread holds.
        unsafe { obs_source_async_tick_unlock(source.0) }
    }
    fn deinterlacing_enabled(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_deinterlacing(source.0) }
    }
    fn deinterlace_process_last_frame(&self, source: Source, sys_time: u64) {
        // SAFETY: a live source whose async_mutex this thread holds.
        unsafe { obs_source_async_tick_deinterlace_last_frame(source.0, sys_time) }
    }
    fn frame(&self, source: Source, which: Slot) -> Option<Frame> {
        // SAFETY: a live source.
        frame(unsafe { obs_source_async_tick_frame(source.0, slot(which)) })
    }
    fn set_frame(&self, source: Source, which: Slot, value: Option<Frame>) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_set_frame(source.0, slot(which), ptr(value)) }
    }
    fn remove_async_frame(&self, source: Source, value: Frame) {
        // SAFETY: a live source and a frame it held.
        unsafe { obs_source_async_tick_remove_frame(source.0, value.0.as_ptr()) }
    }
    fn last_sys_timestamp(&self, source: Source) -> u64 {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_last_sys_timestamp(source.0) }
    }
    fn set_last_sys_timestamp(&self, source: Source, ts: u64) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_set_last_sys_timestamp(source.0, ts) }
    }
    fn last_frame_ts(&self, source: Source) -> u64 {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_last_frame_ts(source.0) }
    }
    fn set_last_frame_ts(&self, source: Source, ts: u64) {
        // SAFETY: a live source; the adapter returns the address of its
        // aligned `uint64_t last_frame_ts`, which lives as long as it.
        unsafe { AtomicU64::from_ptr(obs_source_async_tick_last_frame_ts_ptr(source.0)) }
            .store(ts, Ordering::Relaxed);
    }
    fn async_unbuffered(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_unbuffered(source.0) }
    }
    fn queued(&self, source: Source) -> usize {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_queued(source.0) }
    }
    fn queued_frame(&self, source: Source, index: usize) -> Frame {
        // SAFETY: a live source, `index` below the count read before; the
        // queue holds no NULL.
        let queued = unsafe { obs_source_async_tick_queued_frame(source.0, index) };
        Frame(NonNull::new(queued).unwrap_or(NonNull::dangling()))
    }
    fn erase_front(&self, source: Source) {
        // SAFETY: a live source with a queued frame.
        unsafe { obs_source_async_tick_erase_front(source.0) }
    }
    fn count_queue(&self, source: Source, queued: usize, dropped: usize) {
        // SAFETY: a live source; the counters are atomic.
        unsafe { obs_source_async_tick_count_queue(source.0, queued, dropped) }
    }
    fn timestamp(&self, value: Frame) -> u64 {
        // SAFETY: a queued frame.
        unsafe { obs_source_async_tick_timestamp(value.0.as_ptr()) }
    }
    fn add_ref(&self, value: Frame) {
        // SAFETY: a frame the source holds.
        unsafe { obs_source_async_tick_add_ref(value.0.as_ptr()) }
    }
    fn drop_ref(&self, value: Frame) {
        // SAFETY: the frame the filters returned.
        unsafe { obs_source_async_tick_drop_ref(value.0.as_ptr()) }
    }
    fn filter_async_video(&self, source: Source, value: Frame) -> Option<Frame> {
        // SAFETY: a live source and a frame it holds.
        frame(unsafe { obs_source_async_tick_filter(source.0, value.0.as_ptr()) })
    }
    fn set_async_texture_size(&self, source: Source, value: Frame) -> bool {
        // SAFETY: a live source and its current frame.
        unsafe { obs_source_async_tick_set_texture_size(source.0, value.0.as_ptr()) }
    }
    fn set_async_update_texture(&self, source: Source, update: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_set_update_texture(source.0, update) }
    }
}

/// `async_tick(source)`.
///
/// # Safety
/// `source` is a live source with `OBS_SOURCE_ASYNC`, ticked on the video
/// thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn async_tick(source: *mut c_void) {
    async_tick::async_tick(&Libobs, Source(source));
}
