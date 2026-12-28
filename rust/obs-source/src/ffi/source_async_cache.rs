//! C ABI for `libobs/obs-source-async-cache.c.h`: `cache_video()`, which
//! `obs_source_output_video_internal()` runs for every frame an async source
//! outputs, and `free_async_cache()`, with the `clean_cache()` step. Both
//! are declared in `obs-internal.h` without `EXPORT`, so the shims stay
//! hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_cache`]) over
//! [`super::async_frames`], the owner of the queue, the cache, its key and
//! `async_mutex`. Like the C, nothing checks the source or the frame:
//! `obs_source_output_video_internal()` passes a live source and a non-NULL
//! frame. Frame pointers cross as they are.
//!
//! No intentional differences from C.

use core::ffi::{c_long, c_void};
use core::ptr::null_mut;

use super::async_frames::{AsyncFrames, Frame, Source};
use crate::async_cache::{self, Host};
use crate::async_tick::Slot;

unsafe extern "C" {
    fn obs_source_async_tick_count_received(source: *mut c_void, refused: bool);
}

/// The live libobs source the caller hands over.
#[derive(Debug, Clone, Copy)]
pub struct Libobs;

impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Guard<'a> = AsyncFrames;
    fn lock(&self, source: Source) -> AsyncFrames {
        AsyncFrames::lock(source)
    }
    fn count_received(&self, source: Source, refused: bool) {
        // SAFETY: a live source; the counters are atomic.
        unsafe { obs_source_async_tick_count_received(source.as_ptr(), refused) }
    }
    fn queued(&self, frames: &AsyncFrames) -> usize {
        frames.queued()
    }
    fn cache_width(&self, frames: &AsyncFrames) -> u32 {
        frames.cache_width()
    }
    fn cache_height(&self, frames: &AsyncFrames) -> u32 {
        frames.cache_height()
    }
    fn cache_format(&self, frames: &AsyncFrames) -> i32 {
        frames.cache_format()
    }
    fn cache_full_range(&self, frames: &AsyncFrames) -> bool {
        frames.cache_full_range()
    }
    fn cache_trc(&self, frames: &AsyncFrames) -> u8 {
        frames.cache_trc()
    }
    fn set_cache_width(&self, frames: &AsyncFrames, width: u32) {
        frames.set_cache_width(width);
    }
    fn set_cache_height(&self, frames: &AsyncFrames, height: u32) {
        frames.set_cache_height(height);
    }
    fn set_cache_format(&self, frames: &AsyncFrames, format: i32) {
        frames.set_cache_format(format);
    }
    fn set_cache_full_range(&self, frames: &AsyncFrames, full_range: bool) {
        frames.set_cache_full_range(full_range);
    }
    fn set_cache_trc(&self, frames: &AsyncFrames, trc: u8) {
        frames.set_cache_trc(trc);
    }
    fn width(&self, frame: Frame) -> u32 {
        frame.width()
    }
    fn height(&self, frame: Frame) -> u32 {
        frame.height()
    }
    fn format(&self, frame: Frame) -> i32 {
        frame.format()
    }
    fn full_range(&self, frame: Frame) -> bool {
        frame.full_range()
    }
    fn trc(&self, frame: Frame) -> u8 {
        frame.trc()
    }
    fn set_format(&self, frame: Frame, format: i32) {
        frame.set_format(format);
    }
    fn clear_prev_frame(&self, frame: Frame) {
        frame.clear_prev_frame();
    }
    fn set_refs(&self, frame: Frame, refs: c_long) {
        frame.set_refs(refs);
    }
    fn add_ref(&self, frame: Frame) {
        frame.add_ref();
    }
    fn drop_ref(&self, frame: Frame) -> c_long {
        // SAFETY: `Host::drop_ref`: the cache entry's own reference, whose
        // entry `free_async_cache()` clears before it returns.
        unsafe { frame.drop_ref() }
    }
    fn cache_len(&self, frames: &AsyncFrames) -> usize {
        frames.cached()
    }
    fn entry_frame(&self, frames: &AsyncFrames, index: usize) -> Option<Frame> {
        frames.entry_frame(index)
    }
    fn entry_used(&self, frames: &AsyncFrames, index: usize) -> bool {
        frames.entry_used(index)
    }
    fn set_entry_used(&self, frames: &AsyncFrames, index: usize, used: bool) {
        frames.set_entry_used(index, used);
    }
    fn entry_unused_count(&self, frames: &AsyncFrames, index: usize) -> c_long {
        frames.entry_unused_count(index)
    }
    fn set_entry_unused_count(&self, frames: &AsyncFrames, index: usize, count: c_long) {
        frames.set_entry_unused_count(index, count);
    }
    fn erase_entry(&self, frames: &AsyncFrames, index: usize) {
        frames.erase_entry(index);
    }
    fn push_entry(&self, frames: &AsyncFrames, frame: Frame) {
        frames.push_entry(frame);
    }
    fn clear_cache(&self, frames: &AsyncFrames) {
        frames.clear_cache();
    }
    fn clear_queue(&self, frames: &AsyncFrames) {
        frames.clear_queue();
    }
    fn clear_cur_async_frame(&self, frames: &AsyncFrames) {
        frames.set_frame(Slot::Cur, None);
    }
    fn clear_prev_async_frame(&self, frames: &AsyncFrames) {
        frames.set_frame(Slot::Prev, None);
    }
    fn create(&self, format: i32, width: u32, height: u32) -> Option<Frame> {
        Frame::create(format, width, height)
    }
    fn destroy(&self, frame: Frame) {
        // SAFETY: `Host::destroy`: the count is 0, or the frame has only the
        // reference of an unused entry. The core drops the entry next, under
        // the same lock, without another look at its frame.
        unsafe { frame.destroy() }
    }
    fn copy(&self, dst: Frame, src: Frame) {
        // SAFETY: `Host::copy`: an entry made for the cache's key, which is
        // the size and convert type of `src`. It is marked used and not
        // queued yet, so no other thread has it.
        unsafe { dst.copy_from(src) }
    }
}

/// `free_async_cache(source)`.
///
/// # Safety
/// `source` is a live source; the caller holds its `async_mutex`, as
/// `obs_source_output_video_internal()` and `cache_video()` do.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_async_cache(source: *mut c_void) {
    // SAFETY: the caller's live source, whose mutex the caller holds.
    if let Some(frames) = unsafe { Source::new(source).map(|s| AsyncFrames::held(s)) } {
        async_cache::free_async_cache(&Libobs, &frames);
    }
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
    // SAFETY: the caller's live source and frame. The frame is only read
    // and copied from.
    let (source, input) = unsafe { (Source::new(source), Frame::new(frame.cast_mut())) };
    source
        .zip(input)
        .and_then(|(source, input)| async_cache::cache_video(&Libobs, source, input))
        .map_or(null_mut(), Frame::as_ptr)
}
