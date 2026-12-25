//! Safe core of `libobs/obs-source-async-tick.c.h`: what
//! `obs_source_video_tick()` runs once a tick for a source with
//! `OBS_SOURCE_ASYNC`, the hidden `async_tick()` (declared in
//! `obs-source.c.h` without `EXPORT`), and its two steps.
//!
//! - [`async_tick`]: the canvas frame time read before the lock; under
//!   `async_mutex`, [`crate::video_tick::async_route`] for
//!   `deinterlacing_enabled()`: `Deinterlace` runs
//!   `deinterlace_process_last_frame()`; `Closest` releases
//!   `cur_async_frame` with `remove_async_frame()` (the field read for the
//!   check and again for the call), stores NULL, then stores
//!   [`get_closest_frame`]. Then `last_sys_timestamp`, [`filter_frame`]
//!   of `prev_async_frame` only on the same `Deinterlace` route
//!   (`deinterlace_mode` is read once a tick, #7385), then of
//!   `cur_async_frame`,
//!   and when a current frame is left (read for the check and again for
//!   the call) `async_update_texture` from `set_async_texture_size()`.
//! - [`filter_frame`]: the slot read; a frame gets one more reference,
//!   goes through `filter_async_video()`, and the frame that comes back
//!   (not the one passed in) loses one. The slot is stored, NULL included,
//!   also when it was NULL.
//! - [`get_closest_frame`]: an empty queue returns NULL before anything
//!   else is read. Otherwise each queued frame's timestamp, oldest first,
//!   then [`crate::async_pacing::pace`] with `last_frame_ts`,
//!   `last_sys_timestamp` and `async_unbuffered`; the dropped frames off
//!   the front one at a time (the front read, erased, then
//!   `remove_async_frame()`), `last_frame_ts` stored, and the front frame
//!   read and erased when the pacing takes it.
//!
//! The timestamps go in a stack array of [`MAX_ASYNC_FRAMES`], or in a
//! heap array when more are queued (`cache_video()` checks the count with
//! `async_mutex` unlocked, so sources that output from several threads can
//! queue a few more); the C's heap array is `bmalloc()`'d and `bfree()`'d
//! within the call, this one a `Vec`, so nothing differs once the call
//! returns. Every decision is [`crate::video_tick`] and
//! [`crate::async_pacing`]. The fields, the mutex, the queue, the
//! references and every call are reached through the [`Host`] trait one
//! access at a time; in libobs the queue, the slots and the mutex are
//! [`crate::ffi::async_frames`]'s (#7690).
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::async_pacing::{self, State};
use crate::video_tick::{self, AsyncRoute};

/// `MAX_ASYNC_FRAMES` (`obs-source.c.h`): the stack array's length.
pub const MAX_ASYNC_FRAMES: usize = 30;

/// Which of the source's two frame slots [`filter_frame`] runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// `source->prev_async_frame`.
    Prev,
    /// `source->cur_async_frame`.
    Cur,
}

/// The source's fields, `async_mutex`, the frame queue, the references and
/// the calls the tick makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A non-null `struct obs_source_frame *`.
    type Frame: Copy;
    /// `async_mutex`, held: the fields it guards are read and written
    /// through it, and dropping it is
    /// `pthread_mutex_unlock(&source->async_mutex)`.
    type Guard<'a>
    where
        Self: 'a;

    /// `obs_video_stats_frame_time(&obs->video.stats)`.
    fn frame_time(&self) -> u64;
    /// `pthread_mutex_lock(&source->async_mutex)`.
    fn lock(&self, source: Self::Source) -> Self::Guard<'_>;
    /// `deinterlacing_enabled(source)`: `source->deinterlace_mode !=
    /// OBS_DEINTERLACE_MODE_DISABLE`.
    fn deinterlacing_enabled(&self, source: Self::Source) -> bool;
    /// `deinterlace_process_last_frame(source, sys_time)`.
    fn deinterlace_process_last_frame(&self, source: Self::Source, sys_time: u64);
    /// `source->cur_async_frame` or `source->prev_async_frame`; `None` is
    /// NULL.
    fn frame(&self, guard: &Self::Guard<'_>, slot: Slot) -> Option<Self::Frame>;
    /// `source->cur_async_frame = frame` or `source->prev_async_frame =
    /// frame`.
    fn set_frame(&self, guard: &Self::Guard<'_>, slot: Slot, frame: Option<Self::Frame>);
    /// `remove_async_frame(source, frame)`.
    fn remove_async_frame(&self, source: Self::Source, frame: Self::Frame);
    /// `source->last_sys_timestamp`.
    fn last_sys_timestamp(&self, source: Self::Source) -> u64;
    /// `source->last_sys_timestamp = ts`.
    fn set_last_sys_timestamp(&self, source: Self::Source, ts: u64);
    /// `source->last_frame_ts`.
    fn last_frame_ts(&self, source: Self::Source) -> u64;
    /// `source->last_frame_ts = ts`.
    fn set_last_frame_ts(&self, source: Self::Source, ts: u64);
    /// `source->async_unbuffered`.
    fn async_unbuffered(&self, source: Self::Source) -> bool;
    /// `source->async_frames.num`.
    fn queued(&self, guard: &Self::Guard<'_>) -> usize;
    /// `source->async_frames.array[index]`; `None` past the end.
    fn queued_frame(&self, guard: &Self::Guard<'_>, index: usize) -> Option<Self::Frame>;
    /// `da_erase(source->async_frames, 0)`.
    fn erase_front(&self, guard: &Self::Guard<'_>);
    /// `obs_source_async_count_queue(source, queued, dropped)`: the source
    /// profiler's queue counters (#5992). Nothing by default.
    fn count_queue(&self, _source: Self::Source, _queued: usize, _dropped: usize) {}
    /// `frame->timestamp`.
    fn timestamp(&self, frame: Self::Frame) -> u64;
    /// `os_atomic_inc_long(&frame->refs)`.
    fn add_ref(&self, frame: Self::Frame);
    /// `os_atomic_dec_long(&frame->refs)` (the result is not looked at).
    /// The caller gives up a reference it has; the frame lives on the one of
    /// the cache.
    fn drop_ref(&self, frame: Self::Frame);
    /// `filter_async_video(source, frame)`; `None` is NULL.
    fn filter_async_video(&self, source: Self::Source, frame: Self::Frame) -> Option<Self::Frame>;
    /// `set_async_texture_size(source, frame)`.
    fn set_async_texture_size(&self, source: Self::Source, frame: Self::Frame) -> bool;
    /// `source->async_update_texture = update`.
    fn set_async_update_texture(&self, source: Self::Source, update: bool);
}

/// `async_tick(source)`.
pub fn async_tick<H: Host>(host: &H, source: H::Source) {
    let sys_time = host.frame_time();

    let locked = host.lock(source);
    let guard = &locked;

    // Read once: `async_mutex` does not guard the mode, and a switch on
    // another thread during the tick must not give the two steps below
    // different modes (#7385).
    let deinterlace =
        video_tick::async_route(host.deinterlacing_enabled(source)) == AsyncRoute::Deinterlace;

    if deinterlace {
        host.deinterlace_process_last_frame(source, sys_time);
    } else {
        // The C reads cur_async_frame for the check and again for the call.
        if host.frame(guard, Slot::Cur).is_some()
            && let Some(cur) = host.frame(guard, Slot::Cur)
        {
            host.remove_async_frame(source, cur);
            host.set_frame(guard, Slot::Cur, None);
        }

        let closest = get_closest_frame(host, source, guard, sys_time);
        host.set_frame(guard, Slot::Cur, closest);
    }

    host.set_last_sys_timestamp(source, sys_time);

    if deinterlace {
        filter_frame(host, source, guard, Slot::Prev);
    }
    filter_frame(host, source, guard, Slot::Cur);

    if host.frame(guard, Slot::Cur).is_some()
        && let Some(cur) = host.frame(guard, Slot::Cur)
    {
        let update = host.set_async_texture_size(source, cur);
        host.set_async_update_texture(source, update);
    }

    drop(locked);
}

/// `filter_frame(source, &source->prev_async_frame)` or
/// `filter_frame(source, &source->cur_async_frame)`.
pub fn filter_frame<H: Host>(host: &H, source: H::Source, guard: &H::Guard<'_>, slot: Slot) {
    let mut frame = host.frame(guard, slot);
    if let Some(input) = frame {
        host.add_ref(input);
        frame = host.filter_async_video(source, input);
        if let Some(output) = frame {
            host.drop_ref(output);
        }
    }

    host.set_frame(guard, slot, frame);
}

/// `get_closest_frame(source, sys_time)`, with `async_mutex` held.
pub fn get_closest_frame<H: Host>(
    host: &H,
    source: H::Source,
    guard: &H::Guard<'_>,
    sys_time: u64,
) -> Option<H::Frame> {
    let num = host.queued(guard);
    if num == 0 {
        host.count_queue(source, 0, 0);
        return None;
    }

    let mut stack = [0_u64; MAX_ASYNC_FRAMES];
    let mut heap = Vec::new();
    let timestamps: &mut [u64] = if num > MAX_ASYNC_FRAMES {
        heap.resize(num, 0);
        &mut heap
    } else {
        stack.get_mut(..num).unwrap_or_default()
    };
    for (index, ts) in timestamps.iter_mut().enumerate() {
        if let Some(queued) = host.queued_frame(guard, index) {
            *ts = host.timestamp(queued);
        }
    }

    let state = State {
        last_frame_ts: host.last_frame_ts(source),
        last_sys_timestamp: host.last_sys_timestamp(source),
        async_unbuffered: host.async_unbuffered(source),
    };
    let pacing = async_pacing::pace(timestamps, sys_time, state);

    for _ in 0..pacing.drop_front {
        let Some(dropped) = host.queued_frame(guard, 0) else {
            break;
        };
        host.erase_front(guard);
        host.remove_async_frame(source, dropped);
    }
    host.count_queue(source, num, pacing.drop_front);

    host.set_last_frame_ts(source, pacing.last_frame_ts);

    if pacing.take_first {
        let frame = host.queued_frame(guard, 0);
        host.erase_front(guard);
        return frame;
    }

    None
}
