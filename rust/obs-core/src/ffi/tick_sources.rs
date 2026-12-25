//! C ABI for the graphics thread's per-frame source tick,
//! `libobs/obs-video-tick-sources.c.h`: `obs_video_tick_sources()` (#7179).
//! It is declared in `obs-video-tick-sources.h` without `EXPORT`, so the shim
//! stays hidden (`libobs/cmake/rust-hidden.d/obs-core-tick_sources.txt`).
//!
//! The decisions and order are the safe core's ([`crate::tick_sources`]),
//! run on [`Host`] over the C-owned `sources_to_tick` darray and the live
//! core's source table, locks, tick callbacks, frame timing, profiler hooks
//! and source calls. `struct obs_core_data` and `struct obs_source` are never
//! mirrored. The snapshot stays C-owned: it is cleared each frame, never
//! replaced, and freed only by C shutdown.
//!
//! The registry of sources (#7702) and `obs_enum_sources_lock/unlock` are the
//! initialized global core's, so like the original caller this shim is for live
//! libobs, not a synthetic fixture. The walk allocates nothing.

use crate::context_registry::Place;
use crate::ffi::context_registry::{Held, Kind};
use crate::ffi::tick_callbacks::obs_video_tick_callbacks_call;
use crate::ffi::video_frame_timing::obs_video_frame_timing_tick;
use crate::tick_sources::{self, Tick};
use core::ffi::c_void;
use obs_util::ffi::darray::{darray, darray_clear, darray_push_back};

unsafe extern "C" {
    fn obs_core_initialized_field() -> *const *const c_void;
    fn obs_core_tick_callbacks_lock(core: *mut c_void);
    fn obs_core_tick_callbacks_unlock(core: *mut c_void);
    fn obs_video_tick_sources_array(data: *mut c_void) -> *mut darray;
    fn obs_enum_sources_lock();
    fn obs_enum_sources_unlock();
    fn obs_source_removed(source: *const c_void) -> bool;
    fn obs_source_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_release(source: *mut c_void);
    fn obs_source_video_tick(source: *mut c_void, seconds: f32);
    fn source_profiler_source_tick_start() -> u64;
    fn source_profiler_source_tick_end(source: *mut c_void, start: u64);
}

/// The live core and its C-owned `sources_to_tick` storage.
struct Host {
    core: *mut c_void,
    data: *mut c_void,
    array: *mut darray,
    /// Where the walk over the sources is, while it holds their mutex.
    walk: Option<(Held, Place)>,
}

impl Host {
    /// The source at the walk's place or after it; the walk moves past it.
    fn step(&mut self) -> Option<*mut c_void> {
        let (sources, place) = self.walk.as_mut()?;
        let (at, source) = sources.at(*place)?;
        *place = at.past();
        Some(source.as_ptr())
    }
}

// SAFETY: each method is one step of the C original on the live core data;
// the caller keeps the core and its data alive for the whole pass, and the
// safe core takes each lock only around its matching phase.
impl Tick for Host {
    type Source = *mut c_void;

    fn frame_seconds(&mut self, cur_time: u64, last_time: u64, interval_ns: u64) -> f32 {
        obs_video_frame_timing_tick(cur_time, last_time, interval_ns).seconds
    }

    fn lock_draw_callbacks(&mut self) {
        // SAFETY: the core is initialized and live for the whole pass; the
        // recursive draw mutex protects the callback dispatch.
        unsafe { obs_core_tick_callbacks_lock(self.core) };
    }

    fn call_tick_callbacks(&mut self, seconds: f32) {
        // SAFETY: called between lock/unlock of the same core's draw mutex.
        unsafe { obs_video_tick_callbacks_call(self.data, seconds) };
    }

    fn unlock_draw_callbacks(&mut self) {
        // SAFETY: this thread acquired the same core's draw mutex in
        // lock_draw_callbacks.
        unsafe { obs_core_tick_callbacks_unlock(self.core) };
    }

    fn clear_snapshot(&mut self) {
        // SAFETY: the snapshot is C-owned and valid for the live core; clear
        // keeps its capacity, exactly as da_clear() does.
        unsafe { darray_clear(self.array) };
    }

    fn lock_sources(&mut self) {
        // SAFETY: the live core's recursive sources_mutex, not held by this
        // thread (the safe core locks once and unlocks once).
        let sources = unsafe {
            obs_enum_sources_lock();
            Held::new(Kind::Source)
        };
        self.walk = Some((sources, Place::default()));
    }

    fn first_source(&mut self) -> Option<Self::Source> {
        self.step()
    }

    fn removed(&mut self, source: Self::Source) -> bool {
        // SAFETY: a source in the core's live list or snapshot.
        unsafe { obs_source_removed(source) }
    }

    fn get_ref(&mut self, source: Self::Source) -> Option<Self::Source> {
        // SAFETY: a live source under sources_mutex; a NULL return means the
        // source was destroyed and must not be pushed.
        let reference = unsafe { obs_source_get_ref(source) };
        (!reference.is_null()).then_some(reference)
    }

    fn push_snapshot(&mut self, source: Self::Source) {
        // SAFETY: the snapshot is C-owned and valid; the pushed pointer is a
        // non-NULL reference from get_ref. Storage is never replaced here.
        unsafe {
            darray_push_back(
                size_of::<*mut c_void>(),
                self.array,
                (&raw const source).cast(),
            )
        };
    }

    fn next_source(&mut self, _: Self::Source) -> Option<Self::Source> {
        self.step()
    }

    fn unlock_sources(&mut self) {
        self.walk = None;
        // SAFETY: this thread acquired sources_mutex in lock_sources.
        unsafe { obs_enum_sources_unlock() };
    }

    fn snapshot_len(&mut self) -> usize {
        // SAFETY: the snapshot is C-owned and valid, read with no lock as in
        // the original; a shorter live length stops the loop after shrink.
        unsafe { (*self.array).num }
    }

    fn snapshot_at(&mut self, index: usize) -> Option<Self::Source> {
        // SAFETY: the safe core supplies index < snapshot_len() just read; the
        // C array holds obs_source_t * rows.
        let source = unsafe { (*self.array).array.cast::<*mut c_void>().add(index).read() };
        (!source.is_null()).then_some(source)
    }

    fn profiler_start(&mut self) -> u64 {
        // SAFETY: the profiler tick hook is valid on the graphics thread.
        unsafe { source_profiler_source_tick_start() }
    }

    fn video_tick(&mut self, source: Self::Source, seconds: f32) {
        // SAFETY: a referenced live source, ticked with no lock held.
        unsafe { obs_source_video_tick(source, seconds) };
    }

    fn profiler_end(&mut self, source: Self::Source, start: u64) {
        // SAFETY: pairs with profiler_start for the same live source.
        unsafe { source_profiler_source_tick_end(source, start) };
    }

    fn release(&mut self, source: Self::Source) {
        // SAFETY: releases the reference taken by get_ref for this snapshot
        // row, whether or not the source was ticked or removed meanwhile.
        unsafe { obs_source_release(source) };
    }
}

/// Tick the source list once and return `cur_time`, as the extracted C body
/// does.
///
/// # Safety
/// OBS must be initialized throughout the call and `data` must be the live
/// `struct obs_core_data *` for the initialized core; graphics-thread-only,
/// following the original C contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_tick_sources(
    data: *mut c_void,
    cur_time: u64,
    last_time: u64,
    interval_ns: u64,
) -> u64 {
    // SAFETY: caller guarantees an initialized core; no field accessor is
    // called on NULL.
    let core = unsafe { *obs_core_initialized_field() }.cast_mut();
    assert!(!core.is_null(), "tick sources require an initialized core");
    assert!(!data.is_null(), "tick sources require core data");
    // SAFETY: data is the live core data; the accessor returns its C-owned
    // snapshot darray, whose storage remains owned by C for the whole pass.
    let array = unsafe { obs_video_tick_sources_array(data) };
    let mut host = Host {
        core,
        data,
        array,
        walk: None,
    };
    // SAFETY: the caller guarantees the live core and graphics-thread
    // contract required by the original C implementation.
    tick_sources::tick(&mut host, cur_time, last_time, interval_ns)
}
