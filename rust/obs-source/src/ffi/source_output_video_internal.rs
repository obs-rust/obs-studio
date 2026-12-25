//! C ABI for `libobs/obs-source-output-video-internal.c.h`:
//! `obs_source_output_video_internal()` (declared in `obs-internal.h`
//! without `EXPORT`, so the shim stays hidden: `rust-hidden.d`), the worker
//! every `obs_source_output_video*()` entry ends in.
//!
//! Runs the safe core ([`crate::output_video_internal`]) over the C-owned
//! source and frame. The two mutexes, the field writes, the atomics, the
//! profiler call, `cache_video()`, `free_async_cache()`, the reference
//! drop, `obs_source_frame_destroy()` and the `async_frames` push are the
//! adapters of `obs-source-output-video-internal-fields.c.h`, each the line
//! of the C it stands for, so the cache, the copy and the queue stay the
//! C's own. A NULL source logs the `obs_source_valid()` line of the public
//! entry, `obs_source_output_video`.
//!
//! Intentional difference from C (#7089): the `last_frame_ts = 0` store is
//! a relaxed 64-bit atomic through the field's address, since the audio
//! monitors read the field with no lock.

use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use core::sync::atomic::{AtomicU64, Ordering};

use super::async_frames::{AsyncFrames, Frame, Source};
use crate::output_video_internal::{self, Host};

unsafe extern "C" {
    fn obs_source_output_internal_lock_audio_buf(source: *mut c_void);
    fn obs_source_output_internal_frame_timestamp(frame: *const c_void) -> u64;
    fn obs_source_output_internal_set_last_output_frame_ts(source: *mut c_void, timestamp: u64);
    fn obs_source_output_internal_unlock_audio_buf(source: *mut c_void);
    fn obs_source_output_internal_set_async_active(source: *mut c_void, active: bool);
    fn obs_source_output_internal_mark_stale(source: *mut c_void);
    fn obs_source_output_internal_last_frame_ts_ptr(source: *mut c_void) -> *mut u64;
    fn obs_source_output_internal_free_cache(source: *mut c_void);
    fn obs_source_output_internal_frame_received(source: *mut c_void);
    fn obs_source_output_internal_cache_video(
        source: *mut c_void,
        frame: *const c_void,
    ) -> *mut c_void;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `LOG_DEBUG` (`util/base.h`).
const LOG_DEBUG: c_int = 400;

/// The live libobs objects the caller hands over.
struct Libobs;

// SAFETY (every method): `source` is the caller's live, non-null source,
// `frame` its live, non-null frame and `cached` a non-null frame
// cache_video() returned for this call; the lock adapters pair as the core
// calls them.
impl Host for Libobs {
    type Source = Source;
    type Frame = *const c_void;
    type Cached = Frame;
    type Guard<'a> = AsyncFrames;
    fn null_source(&self, func: &'static CStr) {
        // SAFETY: static strings match the two %s arguments of the format.
        unsafe {
            blog(
                LOG_DEBUG,
                c"%s: Null '%s' parameter".as_ptr(),
                func.as_ptr(),
                c"source".as_ptr(),
            );
        }
    }
    fn lock_audio_buf(&self, source: Source) {
        // SAFETY: a live, non-null source.
        unsafe { obs_source_output_internal_lock_audio_buf(source.as_ptr()) }
    }
    fn frame_timestamp(&self, frame: *const c_void) -> u64 {
        // SAFETY: a live, non-null frame.
        unsafe { obs_source_output_internal_frame_timestamp(frame) }
    }
    fn set_last_output_frame_ts(&self, source: Source, timestamp: u64) {
        // SAFETY: a live source with its audio_buf_mutex held.
        unsafe { obs_source_output_internal_set_last_output_frame_ts(source.as_ptr(), timestamp) }
    }
    fn unlock_audio_buf(&self, source: Source) {
        // SAFETY: a live source whose audio_buf_mutex this call locked.
        unsafe { obs_source_output_internal_unlock_audio_buf(source.as_ptr()) }
    }
    fn lock_async(&self, source: Source) -> AsyncFrames {
        AsyncFrames::lock(source)
    }
    fn set_async_active(&self, source: Source, active: bool) {
        // SAFETY: a live source with its async_mutex held.
        unsafe { obs_source_output_internal_set_async_active(source.as_ptr(), active) }
    }
    fn mark_textures_stale(&self, source: Source) {
        // SAFETY: a live source with its async_mutex held.
        unsafe { obs_source_output_internal_mark_stale(source.as_ptr()) }
    }
    fn clear_last_frame_ts(&self, source: Source) {
        // SAFETY: a live source with its async_mutex held; the adapter
        // returns the address of its aligned `uint64_t last_frame_ts`.
        unsafe {
            AtomicU64::from_ptr(obs_source_output_internal_last_frame_ts_ptr(
                source.as_ptr(),
            ))
        }
        .store(0, Ordering::Relaxed);
    }
    fn free_async_cache(&self, source: Source) {
        // SAFETY: a live source with its async_mutex held.
        unsafe { obs_source_output_internal_free_cache(source.as_ptr()) }
    }
    fn frame_received(&self, source: Source) {
        // SAFETY: a live, non-null source.
        unsafe { obs_source_output_internal_frame_received(source.as_ptr()) }
    }
    fn cache_video(&self, source: Source, frame: *const c_void) -> Option<Frame> {
        // SAFETY: a live source, no lock held (cache_video() takes
        // async_mutex itself), and a live frame.
        unsafe {
            Frame::new(obs_source_output_internal_cache_video(
                source.as_ptr(),
                frame,
            ))
        }
    }
    fn release_ref(&self, cached: Frame) -> c_long {
        // SAFETY: `Host::release_ref`: the reference `cache_video()` added
        // for this caller.
        unsafe { cached.drop_ref() }
    }
    fn destroy_frame(&self, cached: Frame) {
        // SAFETY: `Host::destroy_frame`: `release_ref()` left 0, so the cache
        // let go of the frame before, and it was never queued.
        unsafe { cached.destroy() }
    }
    fn push_frame(&self, frames: &AsyncFrames, cached: Frame) {
        frames.push(cached);
    }
}

/// `obs_source_output_video_internal(source, frame)`.
///
/// # Safety
/// `source` is NULL or a live source; `frame` is NULL or a live frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_output_video_internal(
    source: *mut c_void,
    frame: *const c_void,
) {
    // SAFETY: NULL or the caller's live source.
    let source = unsafe { Source::new(source) };
    output_video_internal::output_video_internal(
        &Libobs,
        source,
        (!frame.is_null()).then_some(frame),
    );
}
