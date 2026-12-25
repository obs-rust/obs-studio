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
        if self.segments > 0 {
            gl.end_elapsed();
        }
        if self.segments == self.queries.count() && !self.queries.generate(1) {
            return false;
        }
        if !self.queries.begin_elapsed(self.segments) {
            return false;
        }
        self.segments += 1;
        true
    }

    /// Reads the results, which waits for the GPU. False on a GL error; the
    /// next call then tries again.
    fn resolve(&mut self) -> bool {
        if !self.sums.is_empty() {
            return true;
        }
        let mut sums = vec![0u64];
        let mut total = 0u64;
        for segment in 0..self.segments {
            let (elapsed, success) = self.queries.result(segment);
            if !success {
                return false;
            }
            total = total.wrapping_add(elapsed);
            sums.push(total);
        }
        self.sums = sums;
        true
    }
}

impl TimerChains {
    fn add(&mut self, gl: Gl) -> RangeId {
        self.last_id += 1;
        let id = RangeId(self.last_id);
        self.ranges.push(Chain {
            id,
            queries: Queries::new(gl),
            segments: 0,
            run: 0,
            sums: Vec::new(),
        });
        id
    }

    fn remove(&mut self, gl: Gl, id: RangeId) {
        self.stop(gl, id);
        self.ranges.retain(|chain| chain.id != id);
    }

    fn get_mut(&mut self, id: RangeId) -> Option<&mut Chain> {
        self.ranges.iter_mut().find(|chain| chain.id == id)
    }

    /// Ends the chain of `id` if it runs.
    fn stop(&mut self, gl: Gl, id: RangeId) {
        if self.running == Some(id) {
            gl.end_elapsed();
            gl.success_hot("glEndQuery");
            self.running = None;
        }
    }

    fn start(&mut self, gl: Gl, id: RangeId) {
        if let Some(running) = self.running {
            self.stop(gl, running);
        }
        self.last_run += 1;
        let run = self.last_run;
        if let Some(chain) = self.get_mut(id) {
            chain.segments = 0;
            chain.sums.clear();
            chain.run = run;
            self.running = Some(id);
            self.boundary(gl);
        }
    }

    /// Starts the next segment of the chain that runs, and returns its run and
    /// the segment. On a GL error the chain stops, and the timers of this run
    /// give no data.
    fn boundary(&mut self, gl: Gl) -> Option<(u64, usize)> {
        let chain = self.get_mut(self.running?)?;
        if chain.next(gl) {
            return Some((chain.run, chain.segments - 1));
        }
        chain.run = 0;
        self.running = None;
        None
    }

    fn running_run(&self) -> Option<u64> {
        let running = self.running?;
        let chain = self.ranges.iter().find(|chain| chain.id == running)?;
        Some(chain.run)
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
    // SAFETY: as the caller promises.
    let Some(state) = (unsafe { device.as_ref() }) else {
        return std::ptr::null_mut();
    };
    let kind = if state.chains.is_some() {
        Kind::Chained(None)
    } else {
        let mut queries = Queries::new(state.gl);
        if !queries.generate(2) {
            return std::ptr::null_mut();
        }
        Kind::Timestamps(queries)
    };
    Box::into_raw(Box::new(Timer { device, kind }))
}

/// # Safety
/// See [`timer_create`]. The handle is no longer live after this.
pub unsafe fn timer_destroy(timer: *mut Timer) {
    if !timer.is_null() {
        // SAFETY: made by `timer_create`.
        drop(unsafe { Box::from_raw(timer) });
    }
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_begin(timer: *mut Timer) {
    // SAFETY: as the caller promises.
    let Some(timer) = (unsafe { timer.as_mut() }) else {
        return;
    };
    match &mut timer.kind {
        Kind::Timestamps(queries) => queries.record_timestamp(0),
        Kind::Chained(measured) => {
            // SAFETY: the device outlives the timer.
            let device = unsafe { &mut *timer.device };
            let gl = device.gl;
            *measured = device
                .chains
                .as_mut()
                .and_then(|chains| chains.boundary(gl))
                .map(|(run, begin)| Measured {
                    run,
                    begin,
                    end: None,
                });
        }
    }
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_end(timer: *mut Timer) {
    // SAFETY: as the caller promises.
    let Some(timer) = (unsafe { timer.as_mut() }) else {
        return;
    };
    match &mut timer.kind {
        Kind::Timestamps(queries) => queries.record_timestamp(1),
        Kind::Chained(measured) => {
            // SAFETY: the device outlives the timer.
            let device = unsafe { &mut *timer.device };
            let gl = device.gl;
            // A timer belongs to the run it began in.
            *measured = measured.take().and_then(|started| {
                let chains = device.chains.as_mut()?;
                if chains.running_run() != Some(started.run) {
                    return None;
                }
                let (_, end) = chains.boundary(gl)?;
                Some(Measured {
                    end: Some(end),
                    ..started
                })
            });
        }
    }
}

/// The nanoseconds between begin and end, if they are known. Waits for
/// nothing.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn timer_ticks(timer: *const Timer) -> Option<u64> {
    // SAFETY: as the caller promises.
    let timer = unsafe { timer.as_ref() }?;
    match &timer.kind {
        Kind::Timestamps(queries) => {
            // The end is ready last, so ask for it first (#6897).
            if !queries.available(1) || !queries.available(0) {
                return None;
            }
            let (begin, _) = queries.result(0);
            let (end, _) = queries.result(1);
            Some(end.wrapping_sub(begin))
        }
        Kind::Chained(measured) => {
            let Measured {
                run,
                begin,
                end: Some(end),
            } = (*measured)?
            else {
                return None;
            };
            // SAFETY: the device outlives the timer.
            let device = unsafe { &*timer.device };
            let chains = device.chains.as_ref()?;
            let chain = chains.ranges.iter().find(|chain| chain.run == run)?;
            // Empty until the range is resolved.
            let (begin, end) = (chain.sums.get(begin)?, chain.sums.get(end)?);
            Some(end.wrapping_sub(*begin))
        }
    }
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn range_create(device: *mut Device) -> *mut TimerRange {
    // SAFETY: as the caller promises.
    let Some(state) = (unsafe { device.as_mut() }) else {
        return std::ptr::null_mut();
    };
    let gl = state.gl;
    let chain = state.chains.as_mut().map(|chains| chains.add(gl));
    Box::into_raw(Box::new(TimerRange { device, chain }))
}

/// Calls `run` with the chains of the device, for a range that has one.
///
/// # Safety
/// See [`timer_create`].
unsafe fn with_chain<T>(
    range: *mut TimerRange,
    run: impl FnOnce(&mut TimerChains, Gl, RangeId) -> T,
) -> Option<T> {
    // SAFETY: as the caller promises, and the device outlives the range.
    unsafe {
        let range = range.as_ref()?;
        let device = &mut *range.device;
        Some(run(device.chains.as_mut()?, device.gl, range.chain?))
    }
}

/// # Safety
/// See [`timer_create`]. The handle is no longer live after this.
pub unsafe fn range_destroy(range: *mut TimerRange) {
    // SAFETY: as the caller promises; made by `range_create`.
    unsafe {
        with_chain(range, |chains, gl, id| chains.remove(gl, id));
        if !range.is_null() {
            drop(Box::from_raw(range));
        }
    }
}

/// Ends another range that still runs.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn range_begin(range: *mut TimerRange) {
    // SAFETY: as the caller promises.
    unsafe { with_chain(range, |chains, gl, id| chains.start(gl, id)) };
}

/// # Safety
/// See [`timer_create`].
pub unsafe fn range_end(range: *mut TimerRange) {
    // SAFETY: as the caller promises.
    unsafe { with_chain(range, |chains, gl, id| chains.stop(gl, id)) };
}

/// Makes the times of the range's timers available, and returns if they are
/// not valid (`disjoint`). Waits for the GPU if the timers are chained.
///
/// # Safety
/// See [`timer_create`].
pub unsafe fn range_is_disjoint(range: *mut TimerRange) -> bool {
    // SAFETY: as the caller promises.
    let resolved = unsafe {
        with_chain(range, |chains, _, id| {
            let running = chains.running == Some(id);
            chains
                .get_mut(id)
                .is_some_and(|chain| !running && chain.run != 0 && chain.resolve())
        })
    };
    // Timestamps are always valid.
    resolved.is_some_and(|resolved| !resolved)
}
