//! `obs_video_tick_sources()`, the graphics thread's per-frame tick of the
//! source list, moved out of `obs-video.c.h` (#7179).
//!
//! One frame has three phases:
//! 1. compute the frame `seconds`; under `draw_callbacks_mutex` only, dispatch
//!    the tick callbacks;
//! 2. clear the C-owned `sources_to_tick` snapshot, then under `sources_mutex`
//!    walk the uuid-ordered source list: a removed source is skipped before
//!    `obs_source_get_ref()`, and only a non-NULL reference is pushed;
//! 3. unlocked, re-read the live snapshot length for every index: a source
//!    still live gets the profiler start, `obs_source_video_tick()` and the
//!    profiler end around it; every source, removed or not, is released.
//!
//! The snapshot keeps its C capacity across frames and holds stale pointers
//! after the pass; it is cleared at the start of phase 2 and freed only at
//! shutdown. [`Tick`] is the seam: every method is one step of the original,
//! in the order it took it, and every field it touches stays C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The frame pass as the original sees it; each method is one C step.
pub trait Tick {
    /// `obs_source_t *`, opaque here.
    type Source: Copy;

    /// `obs_video_frame_timing_tick(cur_time, last_time, interval_ns).seconds`.
    fn frame_seconds(&mut self, cur_time: u64, last_time: u64, interval_ns: u64) -> f32;
    /// Lock `data->draw_callbacks_mutex`.
    fn lock_draw_callbacks(&mut self);
    /// `obs_video_tick_callbacks_call(data, seconds)` under the draw lock.
    fn call_tick_callbacks(&mut self, seconds: f32);
    /// Unlock `data->draw_callbacks_mutex`.
    fn unlock_draw_callbacks(&mut self);
    /// `da_clear(data->sources_to_tick)`.
    fn clear_snapshot(&mut self);
    /// Lock `data->sources_mutex`.
    fn lock_sources(&mut self);
    /// `data->sources`.
    fn first_source(&mut self) -> Option<Self::Source>;
    /// `obs_source_removed(source)`.
    fn removed(&mut self, source: Self::Source) -> bool;
    /// `obs_source_get_ref(source)`, NULL as `None`.
    fn get_ref(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// Push a reference into `data->sources_to_tick`.
    fn push_snapshot(&mut self, source: Self::Source);
    /// The next uuid-ordered source from `source`.
    fn next_source(&mut self, source: Self::Source) -> Option<Self::Source>;
    /// Unlock `data->sources_mutex`.
    fn unlock_sources(&mut self);
    /// The live `data->sources_to_tick.num`.
    fn snapshot_len(&mut self) -> usize;
    /// The live `data->sources_to_tick.array[index]`, NULL as `None`.
    fn snapshot_at(&mut self, index: usize) -> Option<Self::Source>;
    /// `source_profiler_source_tick_start()`.
    fn profiler_start(&mut self) -> u64;
    /// `obs_source_video_tick(source, seconds)`.
    fn video_tick(&mut self, source: Self::Source, seconds: f32);
    /// `source_profiler_source_tick_end(source, start)`.
    fn profiler_end(&mut self, source: Self::Source, start: u64);
    /// `obs_source_release(source)`.
    fn release(&mut self, source: Self::Source);
}

/// Tick the source list once and return `cur_time` unchanged.
pub fn tick<T: Tick>(t: &mut T, cur_time: u64, last_time: u64, interval_ns: u64) -> u64 {
    let seconds = t.frame_seconds(cur_time, last_time, interval_ns);

    t.lock_draw_callbacks();
    t.call_tick_callbacks(seconds);
    t.unlock_draw_callbacks();

    t.clear_snapshot();
    t.lock_sources();
    let mut source = t.first_source();
    while let Some(current) = source {
        if !t.removed(current)
            && let Some(reference) = t.get_ref(current)
        {
            t.push_snapshot(reference);
        }
        source = t.next_source(current);
    }
    t.unlock_sources();

    let mut index = 0;
    while index < t.snapshot_len() {
        if let Some(source) = t.snapshot_at(index) {
            if !t.removed(source) {
                let start = t.profiler_start();
                t.video_tick(source, seconds);
                t.profiler_end(source, start);
            }
            t.release(source);
        }
        index = index.wrapping_add(1);
    }

    cur_time
}
