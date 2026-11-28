//! Tier 1: the source profiler's GPU timers are destroyed inside the
//! graphics context, and none is left at shutdown (#5892).
//!
//! `gs_timer_destroy()` does nothing outside a graphics context, and
//! `obs_graphics_thread_loop` calls `source_profiler_frame_collect()` after it
//! has left the context. The host here records each destroy outside
//! `enter_graphics`/`leave_graphics` as a leak. OpenGL has no timer ranges
//! (`gs_timer_range_create()` returns NULL), which the `ranges: false` cases
//! model.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

use obs_core::source_profiler::{Handle, Host, RangeData, SourceProfiler};

struct Gpu {
    now: Cell<u64>,
    next: Cell<Handle>,
    ranges: bool,
    depth: Cell<i32>,
    live: RefCell<BTreeSet<Handle>>,
    leaked: RefCell<Vec<Handle>>,
}

impl Gpu {
    fn new(ranges: bool) -> Self {
        Self {
            now: Cell::new(1),
            next: Cell::new(0x9000),
            ranges,
            depth: Cell::new(0),
            live: RefCell::new(BTreeSet::new()),
            leaked: RefCell::new(Vec::new()),
        }
    }

    fn handle(&self) -> Handle {
        let h = self.next.get();
        self.next.set(h + 0x10);
        h
    }

    /// Timers created and never destroyed inside a context.
    fn live_timers(&self) -> usize {
        self.live.borrow().len()
    }
}

impl Host for Gpu {
    fn now_ns(&self) -> u64 {
        let t = self.now.get() + 1;
        self.now.set(t);
        t
    }
    fn enter_graphics(&self) {
        self.depth.set(self.depth.get() + 1);
    }
    fn leave_graphics(&self) {
        self.depth.set(self.depth.get() - 1);
    }
    fn timer_create(&self) -> Handle {
        let h = self.handle();
        self.live.borrow_mut().insert(h);
        h
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, _: Handle) -> Option<u64> {
        Some(5)
    }
    fn timer_destroy(&self, timer: Handle) {
        if self.depth.get() == 0 {
            // gs_timer_destroy(): "called while not in a graphics context".
            self.leaked.borrow_mut().push(timer);
            return;
        }
        assert!(self.live.borrow_mut().remove(&timer), "destroyed twice");
    }
    fn range_create(&self) -> Handle {
        if self.ranges { self.handle() } else { 0 }
    }
    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}
    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData {
            disjoint: false,
            frequency: 1_000_000_000,
        }
    }
    fn range_destroy(&self, _: Handle) {}
    fn is_async_video(&self, _: Handle) -> bool {
        false
    }
    fn last_async_ts(&self, _: Handle) -> u64 {
        0
    }
    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
}

fn gpu_profiler(host: &Gpu) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    p.enable(true);
    p.gpu_enable(true);
    p
}

/// `frames` frames as `obs_graphics_thread_loop` runs them: ticks, then the
/// render passes inside the graphics context, then the collection outside
/// it.
fn run(p: &SourceProfiler, host: &Gpu, ticked: &[Handle], rendered: &[Handle], frames: usize) {
    for _ in 0..frames {
        p.frame_begin();
        for &source in ticked {
            let start = p.source_tick_start(host);
            p.source_tick_end(source, start, host);
        }
        host.enter_graphics();
        p.render_begin(host);
        for &source in rendered {
            if let Some((start, timer)) = p.source_render_begin(host) {
                p.source_render_end(source, start, timer, host);
            }
        }
        p.render_end(host);
        host.leave_graphics();
        p.frame_collect(host);
    }
}

#[test]
fn collected_timers_are_destroyed_in_the_graphics_context() {
    for ranges in [true, false] {
        let host = Gpu::new(ranges);
        let p = gpu_profiler(&host);
        // Two sources, one drawn twice: three timers a frame.
        run(&p, &host, &[1, 2], &[1, 1, 2], 300);
        assert_eq!(host.leaked.borrow().len(), 0, "ranges={ranges}");
        // Only the last frame, which no collection has reached yet.
        assert_eq!(host.live_timers(), 3, "ranges={ranges}");
    }
}

#[test]
fn a_rendered_source_that_is_not_ticked_keeps_no_timer() {
    let host = Gpu::new(false);
    let p = gpu_profiler(&host);
    run(&p, &host, &[1], &[1, 2], 300);
    assert_eq!(host.leaked.borrow().len(), 0);
    assert_eq!(host.live_timers(), 1);
}

#[test]
fn free_destroys_every_timer_and_turns_the_profiler_off() {
    for ranges in [true, false] {
        let host = Gpu::new(ranges);
        let p = gpu_profiler(&host);
        run(&p, &host, &[1, 2], &[1, 2], 10);
        p.free(&host);
        assert_eq!(host.leaked.borrow().len(), 0, "ranges={ranges}");
        assert_eq!(host.live_timers(), 0, "ranges={ranges}");
        assert!(!p.is_enabled());
        assert!(!p.is_gpu_enabled());
        assert_eq!(host.depth.get(), 0, "context left as entered");
    }
}

#[test]
fn free_without_samples_is_harmless() {
    let host = Gpu::new(false);
    let p = SourceProfiler::new();
    p.free(&host);
    p.free(&host);
    assert_eq!(host.live_timers(), 0);
}
