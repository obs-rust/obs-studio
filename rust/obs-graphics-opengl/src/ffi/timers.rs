//! GPU timers: the `gs_timer` functions of `libobs-opengl/gl-subsystem.c.h`
//! and `gl-timer-readback.h`.
//!
//! A timer is two `GL_TIMESTAMP` queries or, when the driver has none, a pair
//! of boundaries in the chain of a range. While a range runs, one
//! `GL_TIME_ELAPSED` query always runs, and the begin and end of every timer
//! end it and start the next, because elapsed queries cannot nest and timers
//! do. The time of a timer is the sum of the segments between its boundaries.

use super::device::Device;
use super::gl::{Gl, Queries};

/// The timer ranges of a device, for chained timers.
#[derive(Default)]
pub struct TimerChains {
    ranges: Vec<Chain>,
    /// The range whose chain runs.
    running: Option<RangeId>,
    last_run: u64,
    last_id: u64,
}

/// Names a range for as long as the device lives.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RangeId(u64);

struct Chain {
    id: RangeId,
    /// One per segment, used again by every run.
    queries: Queries,
    segments: usize,
    /// The current run, or 0 if there was none or a GL error ended it.
    run: u64,
    /// `sums[i]` is the time of the segments before segment `i`. Empty until
    /// [`TimerChains::resolve`].
    sums: Vec<u64>,
}

impl Chain {
    /// `timer_chain_next`: ends the running segment and starts the next. False
    /// on a GL error.
    fn next(&mut self, gl: Gl) -> bool {
        todo!()
    }

    /// Reads the results, which waits for the GPU. False on a GL error; the
    /// next call then tries again.
    fn resolve(&mut self) -> bool {
        todo!()
    }
}

impl TimerChains {
    fn add(&mut self, gl: Gl) -> RangeId {
        todo!()
    }

    fn remove(&mut self, gl: Gl, id: RangeId) {
        todo!()
    }

    fn get_mut(&mut self, id: RangeId) -> Option<&mut Chain> {
        todo!()
    }

    /// Ends the chain of `id` if it runs.
    fn stop(&mut self, gl: Gl, id: RangeId) {
        todo!()
    }

    fn start(&mut self, gl: Gl, id: RangeId) {
        todo!()
    }

    /// Starts the next segment of the chain that runs, and returns its run and
    /// the segment. On a GL error the chain stops, and the timers of this run
    /// give no data.
    fn boundary(&mut self, gl: Gl) -> Option<(u64, usize)> {
        todo!()
    }

    fn running_run(&self) -> Option<u64> {
        todo!()
    }
}

/// `struct gs_timer`.
pub struct Timer {
    device: *mut Device,
    kind: Kind,
}

enum Kind {
    /// Before and after.
    Timestamps(Queries),
    Chained(Option<Measured>),
}

/// The segments of a run that a chained timer starts at its begin and end.
#[derive(Clone, Copy)]
struct Measured {
    run: u64,
    begin: usize,
    end: Option<usize>,
}

/// `struct gs_timer_range`.
pub struct TimerRange {
    device: *mut Device,
    /// `None` when timers are timestamps: those need no range, but the source
    /// profiler reads a frame's timers only if the frame has one.
    chain: Option<RangeId>,
}

/// # Safety
/// For all functions here: a handle is null or live, no two threads use the
/// device at once, its context is current, and it outlives its timers.
pub unsafe fn timer_create(device: *mut Device) -> *mut Timer {
    todo!()
}

/// # Safety
/// See [`timer_create`]. The handle is no longer live after this.
pub unsafe fn timer_destroy(timer: *mut Timer) {
    todo!()
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_begin(timer: *mut Timer) {
    todo!()
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_end(timer: *mut Timer) {
    todo!()
}

/// The nanoseconds between begin and end, if they are known. Waits for
/// nothing.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_ticks(timer: *const Timer) -> Option<u64> {
    todo!()
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn range_create(device: *mut Device) -> *mut TimerRange {
    todo!()
}

/// Calls `run` with the chains of the device, for a range that has one.
///
/// # Safety
/// See [`timer_create`].
unsafe fn with_chain<T>(
    range: *mut TimerRange,
    run: impl FnOnce(&mut TimerChains, Gl, RangeId) -> T,
) -> Option<T> {
    todo!()
}

/// # Safety
/// See [`timer_create`]. The handle is no longer live after this.
pub unsafe fn range_destroy(range: *mut TimerRange) {
    todo!()
}

/// Ends another range that still runs.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn range_begin(range: *mut TimerRange) {
    todo!()
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn range_end(range: *mut TimerRange) {
    todo!()
}

/// Makes the times of the range's timers available, and returns if they are
/// not valid (`disjoint`). Waits for the GPU if the timers are chained.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn range_is_disjoint(range: *mut TimerRange) -> bool {
    todo!()
}
