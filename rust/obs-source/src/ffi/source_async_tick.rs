//! C ABI for `libobs/obs-source-async-tick.c.h`: `async_tick()`, which
//! `obs_source_video_tick()` runs once a tick on the video thread for a
//! source with `OBS_SOURCE_ASYNC`, with its `filter_frame()` and
//! `get_closest_frame()` steps. `obs-source.c.h` declares it without
//! `EXPORT`, so the shim stays hidden (`rust-hidden.d`).
//!
//! Runs the safe core ([`crate::async_tick`]) over
//! [`super::async_frames`], the owner of the queue, the two slots and
//! `async_mutex`. The frame time, the timing fields and the calls (`remove_async_frame()`, `deinterlace_process_last_frame()`,
//! `filter_async_video()`, `set_async_texture_size()`) are one access each
//! through the adapters of `obs-source-async-tick-fields.c.h`. Like the C,
//! nothing checks the source: `obs_source_video_tick()` passes a live one.
//! Frame pointers cross as they are.
//!
//! Intentional difference from C (#7089): `last_frame_ts` is stored as a
//! relaxed 64-bit atomic through its address. The audio monitors read it on
//! the source's audio path with no lock (they hold `filter_mutex`, which
//! `async_tick()` takes under `async_mutex`), so the C's plain store was a
//! data race. The value and the order of the writes are the C's.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU64, Ordering};

use super::async_frames::{AsyncFrames, Frame, Source};
use super::source_async_upload::obs_source_async_upload_format;
use crate::async_tick::{self, Host, Released, Slot};
use crate::async_upload::Format;

unsafe extern "C" {
    fn obs_source_async_tick_frame_time() -> u64;
    fn obs_source_async_tick_deinterlacing(source: *const c_void) -> bool;
    fn obs_source_async_tick_deinterlace_last_frame(source: *mut c_void, sys_time: u64);
    fn obs_source_async_tick_remove_frame(source: *mut c_void, frame: *mut c_void);
    fn obs_source_async_tick_last_sys_timestamp(source: *const c_void) -> u64;
    fn obs_source_async_tick_set_last_sys_timestamp(source: *mut c_void, ts: u64);
    fn obs_source_async_tick_last_frame_ts(source: *const c_void) -> u64;
    fn obs_source_async_tick_last_frame_ts_ptr(source: *mut c_void) -> *mut u64;
    fn obs_source_async_tick_unbuffered(source: *const c_void) -> bool;
    fn obs_source_async_tick_count_queue(source: *mut c_void, queued: usize, dropped: usize);
    fn obs_source_async_tick_filter(source: *mut c_void, frame: *mut c_void) -> *mut c_void;
    fn obs_source_async_tick_texture_format(
        source: *const c_void,
    ) -> obs_source_async_upload_format;
    fn obs_source_async_tick_enter_context();
    fn obs_source_async_tick_leave_context();
    fn obs_source_async_tick_set_texture_size(
        source: *mut c_void,
        shape: obs_source_async_upload_format,
    ) -> bool;
    fn obs_source_async_tick_set_update_texture(source: *mut c_void, update: bool);
}

/// The live libobs source the caller hands over.
#[derive(Debug, Clone, Copy)]
pub struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source, a
// frame one the source held when the core read it, and an index below the
// count read before, as the core calls them.
impl Host for Libobs {
    type Source = Source;
    type Frame = Frame;
    type Guard<'a> = AsyncFrames;
    fn frame_time(&self) -> u64 {
        // SAFETY: libobs is up while a source ticks.
        unsafe { obs_source_async_tick_frame_time() }
    }
    fn lock(&self, source: Source) -> AsyncFrames {
        AsyncFrames::lock(source)
    }
    fn deinterlacing_enabled(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_deinterlacing(source.as_ptr()) }
    }
    fn deinterlace_process_last_frame(&self, source: Source, sys_time: u64) {
        // SAFETY: a live source whose async_mutex this thread holds.
        unsafe { obs_source_async_tick_deinterlace_last_frame(source.as_ptr(), sys_time) }
    }
    fn frame(&self, frames: &AsyncFrames, slot: Slot) -> Option<Frame> {
        frames.frame(slot)
    }
    fn set_frame(&self, frames: &AsyncFrames, slot: Slot, frame: Option<Frame>) {
        frames.set_frame(slot, frame);
    }
    fn remove_async_frame(&self, source: Source, value: Frame) {
        // SAFETY: a live source and a frame it held.
        unsafe { obs_source_async_tick_remove_frame(source.as_ptr(), value.as_ptr()) }
    }
    fn last_sys_timestamp(&self, source: Source) -> u64 {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_last_sys_timestamp(source.as_ptr()) }
    }
    fn set_last_sys_timestamp(&self, source: Source, ts: u64) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_set_last_sys_timestamp(source.as_ptr(), ts) }
    }
    fn last_frame_ts(&self, source: Source) -> u64 {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_last_frame_ts(source.as_ptr()) }
    }
    fn set_last_frame_ts(&self, source: Source, ts: u64) {
        // SAFETY: a live source; the adapter returns the address of its
        // aligned `uint64_t last_frame_ts`, which lives as long as it.
        unsafe { AtomicU64::from_ptr(obs_source_async_tick_last_frame_ts_ptr(source.as_ptr())) }
            .store(ts, Ordering::Relaxed);
    }
    fn async_unbuffered(&self, source: Source) -> bool {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_unbuffered(source.as_ptr()) }
    }
    fn queued(&self, frames: &AsyncFrames) -> usize {
        frames.queued()
    }
    fn queued_frame(&self, frames: &AsyncFrames, index: usize) -> Option<Frame> {
        frames.queued_frame(index)
    }
    fn erase_front(&self, frames: &AsyncFrames) {
        frames.erase_front();
    }
    fn count_queue(&self, source: Source, queued: usize, dropped: usize) {
        // SAFETY: a live source; the counters are atomic.
        unsafe { obs_source_async_tick_count_queue(source.as_ptr(), queued, dropped) }
    }
    fn timestamp(&self, frame: Frame) -> u64 {
        frame.timestamp()
    }
    fn add_ref(&self, frame: Frame) {
        frame.add_ref();
    }
    fn drop_ref(&self, frame: Frame) {
        // SAFETY: `Host::drop_ref`: the reference `filter_frame()` added,
        // which `filter_async_video()` handed on with the frame it returned.
        // The slot's frame lives on the cache's reference, as in C.
        unsafe { frame.drop_ref() };
    }
    fn filter_async_video(&self, source: Source, value: Frame) -> Option<Frame> {
        // SAFETY: a live source and a frame it holds.
        unsafe {
            Frame::new(obs_source_async_tick_filter(
                source.as_ptr(),
                value.as_ptr(),
            ))
        }
    }
    fn frame_format(&self, frame: Frame) -> Format {
        Format {
            width: frame.width(),
            height: frame.height(),
            format: frame.format(),
            full_range: frame.full_range(),
            trc: frame.trc(),
        }
    }
    fn texture_format(&self, source: Source) -> Format {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_texture_format(source.as_ptr()) }.into()
    }
    fn enter_context(&self, _: &Released) {
        // SAFETY: libobs video is up while a source ticks.
        unsafe { obs_source_async_tick_enter_context() }
    }
    fn leave_context(&self) {
        // SAFETY: the core's `enter_context()`, on this thread.
        unsafe { obs_source_async_tick_leave_context() }
    }
    fn set_async_texture_size(&self, source: Source, frame: Format) -> bool {
        // SAFETY: a live source, in the graphics context.
        unsafe { obs_source_async_tick_set_texture_size(source.as_ptr(), frame.into()) }
    }
    fn set_async_update_texture(&self, source: Source, update: bool) {
        // SAFETY: a live source.
        unsafe { obs_source_async_tick_set_update_texture(source.as_ptr(), update) }
    }
}

/// `async_tick(source)`.
///
/// # Safety
/// `source` is a live source with `OBS_SOURCE_ASYNC`, ticked on the video
/// thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn async_tick(source: *mut c_void) {
    // SAFETY: the caller's live source.
    if let Some(source) = unsafe { Source::new(source) } {
        async_tick::async_tick(&Libobs, source);
    }
}
