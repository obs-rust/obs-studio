//! C ABI for `libobs/obs-source-async-cache.c.h`: `cache_video()`, which
//! `obs_source_output_video_internal()` runs for every frame an async source
//! outputs, and `free_async_cache()`, with the `clean_cache()` step. Both
//! are declared in `obs-internal.h` without `EXPORT`, so the shims stay
//! hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_cache`]) over the C-owned source:
//! `async_mutex`, the fields, the queue, the cache array, the frames' fields
//! and refs and the frame calls (`obs_source_frame_create()`,
//! `obs_source_frame_destroy()`, `obs_source_frame_copy()`) are one access
//! each through the adapters of `obs-source-async-cache-fields.c.h`. Like
//! the C, nothing checks the source or the frame:
//! `obs_source_output_video_internal()` passes a live source and a non-NULL
//! frame. Frame pointers cross as they are.
//!
//! No intentional differences from C.

use core::ffi::{c_int, c_long, c_void};
use core::ptr::{NonNull, null_mut};

use crate::async_cache::{self, Host};

unsafe extern "C" {
    fn obs_source_async_cache_lock(source: *mut c_void);
    fn obs_source_async_cache_unlock(source: *mut c_void);
    fn obs_source_async_cache_queued(source: *const c_void) -> usize;
    fn obs_source_async_tick_count_received(source: *mut c_void, refused: bool);
    fn obs_source_async_cache_width(source: *const c_void) -> u32;
    fn obs_source_async_cache_height(source: *const c_void) -> u32;
    fn obs_source_async_cache_format(source: *const c_void) -> c_int;
    fn obs_source_async_cache_full_range(source: *const c_void) -> bool;
    fn obs_source_async_cache_trc(source: *const c_void) -> u8;
    fn obs_source_async_cache_set_width(source: *mut c_void, width: u32);
    fn obs_source_async_cache_set_height(source: *mut c_void, height: u32);
    fn obs_source_async_cache_set_format(source: *mut c_void, format: c_int);
    fn obs_source_async_cache_set_full_range(source: *mut c_void, full_range: bool);
    fn obs_source_async_cache_set_trc(source: *mut c_void, trc: u8);
    fn obs_source_async_cache_frame_width(frame: *const c_void) -> u32;
    fn obs_source_async_cache_frame_height(frame: *const c_void) -> u32;
    fn obs_source_async_cache_frame_format(frame: *const c_void) -> c_int;
    fn obs_source_async_cache_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_cache_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_cache_frame_set_format(frame: *mut c_void, format: c_int);
    fn obs_source_async_cache_frame_clear_prev(frame: *mut c_void);
    fn obs_source_async_cache_frame_set_refs(frame: *mut c_void, refs: c_long);
    fn obs_source_async_cache_frame_add_ref(frame: *mut c_void);
    fn obs_source_async_cache_frame_drop_ref(frame: *mut c_void) -> c_long;
    fn obs_source_async_cache_len(source: *const c_void) -> usize;
    fn obs_source_async_cache_entry_frame(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_async_cache_entry_used(source: *const c_void, index: usize) -> bool;
    fn obs_source_async_cache_entry_set_used(source: *mut c_void, index: usize, used: bool);
    fn obs_source_async_cache_entry_unused_count(source: *const c_void, index: usize) -> c_long;
    fn obs_source_async_cache_entry_set_unused_count(
        source: *mut c_void,
        index: usize,
        count: c_long,
    );
    fn obs_source_async_cache_erase(source: *mut c_void, index: usize);
    fn obs_source_async_cache_push(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_cache_clear(source: *mut c_void);
    fn obs_source_async_cache_clear_queue(source: *mut c_void);
    fn obs_source_async_cache_clear_cur(source: *mut c_void);
    fn obs_source_async_cache_clear_prev(source: *mut c_void);
    fn obs_source_async_cache_create(format: c_int, width: u32, height: u32) -> *mut c_void;
    fn obs_source_async_cache_destroy(frame: *mut c_void);
    fn obs_source_async_cache_copy(dst: *mut c_void, src: *const c_void);
}

/// The caller's live source.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A non-null frame, passed on as it is. The frame the source outputs is
/// only read and copied from; the C passes it as `const`.
#[derive(Clone, Copy)]
struct Frame(NonNull<c_void>);

impl Frame {
    fn of(ptr: *mut c_void) -> Self {
        // obs_source_frame_create() and the cache's entries never give NULL
        Frame(NonNull::new(ptr).unwrap_or(NonNull::dangling()))
    }
}

/// The live libobs source the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source,
// `frame` the caller's frame or one the cache holds (or just created), and
// an index below the count read before, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    fn lock(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_lock(source.0) }
    }
    fn unlock(&self, source: Source) {
        // SAFETY: a live source whose mutex this thread holds.
        unsafe { obs_source_async_cache_unlock(source.0) }
    }
    fn queued(&self, source: Source) -> usize {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_queued(source.0) }
    }
    fn count_received(&self, source: Source, refused: bool) {
        // SAFETY: a live source; the counters are atomic.
        unsafe { obs_source_async_tick_count_received(source.0, refused) }
    }
    fn cache_width(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_width(source.0) }
    }
    fn cache_height(&self, source: Source) -> u32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_height(source.0) }
    }
    fn cache_format(&self, source: Source) -> i32 {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_format(source.0) }
    }
    fn cache_full_range(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_full_range(source.0) }
    }
    fn cache_trc(&self, source: Source) -> u8 {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_trc(source.0) }
    }
    fn set_cache_width(&self, source: Source, width: u32) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_set_width(source.0, width) }
    }
    fn set_cache_height(&self, source: Source, height: u32) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_set_height(source.0, height) }
    }
    fn set_cache_format(&self, source: Source, format: i32) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_set_format(source.0, format) }
    }
    fn set_cache_full_range(&self, source: Source, full_range: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_set_full_range(source.0, full_range) }
    }
    fn set_cache_trc(&self, source: Source, trc: u8) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_set_trc(source.0, trc) }
    }
    fn width(&self, frame: Frame) -> u32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_cache_frame_width(frame.0.as_ptr()) }
    }
    fn height(&self, frame: Frame) -> u32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_cache_frame_height(frame.0.as_ptr()) }
    }
    fn format(&self, frame: Frame) -> i32 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_cache_frame_format(frame.0.as_ptr()) }
    }
    fn full_range(&self, frame: Frame) -> bool {
        // SAFETY: a live frame.
        unsafe { obs_source_async_cache_frame_full_range(frame.0.as_ptr()) }
    }
    fn trc(&self, frame: Frame) -> u8 {
        // SAFETY: a live frame.
        unsafe { obs_source_async_cache_frame_trc(frame.0.as_ptr()) }
    }
    fn set_format(&self, frame: Frame, format: i32) {
        // SAFETY: a frame the cache holds.
        unsafe { obs_source_async_cache_frame_set_format(frame.0.as_ptr(), format) }
    }
    fn clear_prev_frame(&self, frame: Frame) {
        // SAFETY: a frame the cache holds.
        unsafe { obs_source_async_cache_frame_clear_prev(frame.0.as_ptr()) }
    }
    fn set_refs(&self, frame: Frame, refs: c_long) {
        // SAFETY: a frame just created.
        unsafe { obs_source_async_cache_frame_set_refs(frame.0.as_ptr(), refs) }
    }
    fn add_ref(&self, frame: Frame) {
        // SAFETY: a frame the cache holds.
        unsafe { obs_source_async_cache_frame_add_ref(frame.0.as_ptr()) }
    }
    fn drop_ref(&self, frame: Frame) -> c_long {
        // SAFETY: a frame the cache holds.
        unsafe { obs_source_async_cache_frame_drop_ref(frame.0.as_ptr()) }
    }
    fn cache_len(&self, source: Source) -> usize {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_len(source.0) }
    }
    fn entry_frame(&self, source: Source, index: usize) -> Frame {
        // SAFETY: a live source, `index` below the count read before.
        Frame::of(unsafe { obs_source_async_cache_entry_frame(source.0, index) })
    }
    fn entry_used(&self, source: Source, index: usize) -> bool {
        // SAFETY: a live source, `index` below the count read before.
        unsafe { obs_source_async_cache_entry_used(source.0, index) }
    }
    fn set_entry_used(&self, source: Source, index: usize, used: bool) {
        // SAFETY: a live source, `index` below the count read before.
        unsafe { obs_source_async_cache_entry_set_used(source.0, index, used) }
    }
    fn entry_unused_count(&self, source: Source, index: usize) -> c_long {
        // SAFETY: a live source, `index` below the count read before.
        unsafe { obs_source_async_cache_entry_unused_count(source.0, index) }
    }
    fn set_entry_unused_count(&self, source: Source, index: usize, count: c_long) {
        // SAFETY: a live source, `index` below the count read before.
        unsafe { obs_source_async_cache_entry_set_unused_count(source.0, index, count) }
    }
    fn erase_entry(&self, source: Source, index: usize) {
        // SAFETY: a live source, `index` below the count read before.
        unsafe { obs_source_async_cache_erase(source.0, index) }
    }
    fn push_entry(&self, source: Source, frame: Frame) {
        // SAFETY: a live source and a frame just created.
        unsafe { obs_source_async_cache_push(source.0, frame.0.as_ptr()) }
    }
    fn clear_cache(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_clear(source.0) }
    }
    fn clear_queue(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_clear_queue(source.0) }
    }
    fn clear_cur_async_frame(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_clear_cur(source.0) }
    }
    fn clear_prev_async_frame(&self, source: Source) {
        // SAFETY: a live source.
        unsafe { obs_source_async_cache_clear_prev(source.0) }
    }
    fn create(&self, format: i32, width: u32, height: u32) -> Frame {
        // SAFETY: allocates; any format and size.
        Frame::of(unsafe { obs_source_async_cache_create(format, width, height) })
    }
    fn destroy(&self, frame: Frame) {
        // SAFETY: a frame the cache held, no longer used.
        unsafe { obs_source_async_cache_destroy(frame.0.as_ptr()) }
    }
    fn copy(&self, dst: Frame, src: Frame) {
        // SAFETY: the cache's frame and the caller's frame, both live.
        unsafe { obs_source_async_cache_copy(dst.0.as_ptr(), src.0.as_ptr()) }
    }
}

/// `free_async_cache(source)`.
///
/// # Safety
/// `source` is a live source; the caller holds its `async_mutex`, as
/// `obs_source_output_video_internal()` and `cache_video()` do.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_async_cache(source: *mut c_void) {
    async_cache::free_async_cache(&Libobs, Source(source));
}

/// `cache_video(source, frame)`: the cached copy with one more reference,
/// or NULL when the queue is full.
///
/// # Safety
/// `source` is a live async source and `frame` a non-NULL frame;
/// `async_mutex` is not held by another caller on this thread in a way the
/// recursive lock could not take.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cache_video(source: *mut c_void, frame: *const c_void) -> *mut c_void {
    let input = Frame::of(frame.cast_mut());
    async_cache::cache_video(&Libobs, Source(source), input).map_or(null_mut(), |f| f.0.as_ptr())
}
