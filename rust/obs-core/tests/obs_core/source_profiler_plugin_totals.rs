//! Tier 1: each plugin's totals over the profiled frames, written at
//! `obs_shutdown()` (#5936, step 2 of #4513).
//!
//! The graphics loop runs as `obs_graphics_thread_loop` does: ticks, render
//! passes, collection. A frame's sample is collected one frame later, so
//! the totals of frame `n` count from the collection of frame `n + 1`. The
//! clock is scripted: every `now_ns` read is listed in call order.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    Handle, Host, PluginTotal, RangeData, SourceLabel, SourceProfiler, totals_lines,
};

const SCENE: Handle = 0x1000;
const A: Handle = 0x2000;
const B: Handle = 0x3000;
const C: Handle = 0x4000;

const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock, the label of each source, and the info lines written.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    info: RefCell<Vec<String>>,
}

impl Sim {
    fn new() -> Self {
        let label = |name: &str, plugin: Option<&str>| SourceLabel {
            name: name.to_owned(),
            plugin: plugin.map(str::to_owned),
        };
        Self {
            times: RefCell::new(VecDeque::new()),
            now: Cell::new(1_000 * MS),
            labels: BTreeMap::from([
                (SCENE, label("Scene", None)),
                (A, label("Camera 2", Some("distroav"))),
                (B, label("Overlay", Some("browser"))),
                (C, label("Camera 3", Some("distroav"))),
            ]),
            info: RefCell::new(Vec::new()),
        }
    }

    /// Scripts the next clock read `after` ns from the last one.
    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    fn info(&self) -> Vec<String> {
        std::mem::take(&mut *self.info.borrow_mut())
    }
}

impl Host for Sim {
    fn now_ns(&self) -> u64 {
        self.times
            .borrow_mut()
            .pop_front()
            .expect("the test scripted every clock read")
    }
    fn enter_graphics(&self) {}
    fn leave_graphics(&self) {}
    fn timer_create(&self) -> Handle {
        0
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, _: Handle) -> Option<u64> {
        None
    }
    fn timer_destroy(&self, _: Handle) {}
    fn range_create(&self) -> Handle {
        0
    }
    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}
    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData::default()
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
    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels.get(&source).cloned().unwrap_or_default()
    }
    fn info(&self, line: &str) {
        self.info.borrow_mut().push(line.to_owned());
    }
}

/// A render pass: the source, its own time, and the passes inside it.
struct Pass(Handle, u64, Vec<Pass>);

fn render(p: &SourceProfiler, host: &Sim, pass: &Pass) {
    if p.is_enabled() {
        host.after(0);
    }
    let Some((start, timer)) = p.source_render_begin(host) else {
        return;
    };
    for child in &pass.2 {
        render(p, host, child);
    }
    host.after(pass.1);
    p.source_render_end(pass.0, start, timer, host);
}

/// One frame: each `(source, tick time)`, then the passes, then the
/// collection. The hooks read the clock only while the profiler is on.
fn frame(p: &SourceProfiler, host: &Sim, ticks: &[(Handle, u64)], passes: &[Pass]) {
    p.frame_begin();
    for &(source, tick) in ticks {
        if p.is_enabled() {
            host.after(0);
            host.after(tick);
        }
        let start = p.source_tick_start(host);
        p.source_tick_end(source, start, host);
    }
    p.render_begin(host);
    for pass in passes {
        render(p, host, pass);
    }
    p.render_end(host);
    p.frame_collect(host);
}

/// A profiler at 60 fps (a limit of 16.6 ms), on.
fn profiler(host: &Sim) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    p.enable(true);
    p
}

fn total(
    plugin: &str,
    render_sum: u64,
    render_max: u64,
    tick_sum: u64,
    late_frames: u64,
) -> PluginTotal {
    PluginTotal {
        plugin: plugin.to_owned(),
        render_sum,
        render_max,
        tick_sum,
        late_frames,
        ..PluginTotal::default()
    }
}

/// Three frames of a scene with A and B, then a frame that collects the
/// third: A has a slow tick in the second frame and a slow render (two
/// passes) in the third. A collecting frame ticks its sources: without a
/// tick, the collection reads the older slot again (the stale-tick quirk of
/// the module docs).
fn three_frames(p: &SourceProfiler, host: &Sim) {
    let ticks = |a: u64| [(SCENE, QUICK), (A, a), (B, QUICK)];
    let scene = |a: u64, b: u64| Pass(SCENE, MS, vec![Pass(A, a, vec![]), Pass(B, b, vec![])]);
    frame(p, host, &ticks(2 * QUICK), &[scene(5 * MS, 2 * MS)]);
    frame(p, host, &ticks(20 * MS), &[scene(3 * MS, MS)]);
    frame(
        p,
        host,
        &ticks(QUICK),
        &[scene(18 * MS, MS), Pass(A, 2 * MS, vec![])],
    );
    frame(p, host, &ticks(QUICK), &[]);
}

#[test]
fn the_block_has_a_header_and_a_line_per_plugin() {
    let totals = [
        total(
            "distroav",
            18_000 * 1_245_999,
            41_209_999,
            18_000 * 20_000,
            3,
        ),
        total("core", 18_000 * 120_000, 900_000, 0, 1),
    ];
    assert_eq!(
        totals_lines(18_000, &totals),
        [
            "Source profiler: plugin totals over 18000 profiled frames (CPU time)",
            "  distroav: render 1.24 ms per frame (max 41.20 ms), tick 0.02 ms per frame, 3 late frames",
            "  core: render 0.12 ms per frame (max 0.90 ms), tick 0.00 ms per frame, 1 late frame",
        ]
    );
    assert_eq!(
        totals_lines(1, &[total("browser", 2 * MS, 2 * MS, QUICK, 0)]),
        [
            "Source profiler: plugin totals over 1 profiled frame (CPU time)",
            "  browser: render 2.00 ms per frame (max 2.00 ms), tick 0.10 ms per frame, 0 late frames",
        ]
    );
    assert!(totals_lines(0, &[]).is_empty(), "no frames, no block");
}

#[test]
fn the_totals_sum_each_plugins_self_time_tick_and_late_frames() {
    let host = Sim::new();
    let p = profiler(&host);
    three_frames(&p, &host);
    let (frames, totals) = p.plugin_totals();
    assert_eq!(frames, 3, "the frames with a collected sample");
    assert_eq!(
        totals,
        [
            // 5 + 3 + (18 + 2) ms; late: the 20 ms tick and the 20 ms render.
            total("distroav", 28 * MS, 20 * MS, 2 * QUICK + 20 * MS + QUICK, 2),
            total("browser", 4 * MS, 2 * MS, 3 * QUICK, 0),
            // The scene's own 1 ms, without its items.
            total("core", 3 * MS, MS, 3 * QUICK, 0),
        ]
    );
}

#[test]
fn the_sources_of_one_plugin_add_up_in_a_frame() {
    let host = Sim::new();
    let p = profiler(&host);
    // A and C are both distroav: 10 + 9 ms in one frame is the plugin's
    // maximum. Neither source is over the limit, so no late frame.
    frame(
        &p,
        &host,
        &[(A, QUICK), (C, QUICK)],
        &[Pass(A, 10 * MS, vec![]), Pass(C, 9 * MS, vec![])],
    );
    frame(&p, &host, &[(A, QUICK), (C, QUICK)], &[]);
    let (frames, totals) = p.plugin_totals();
    assert_eq!(frames, 1);
    assert_eq!(totals, [total("distroav", 19 * MS, 19 * MS, 2 * QUICK, 0)]);
}

#[test]
fn equal_render_totals_are_ordered_by_name() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(
        &p,
        &host,
        &[(SCENE, QUICK), (B, QUICK), (A, QUICK)],
        &[
            Pass(SCENE, MS, vec![]),
            Pass(B, 2 * MS, vec![]),
            Pass(A, 2 * MS, vec![]),
        ],
    );
    frame(&p, &host, &[(SCENE, QUICK), (B, QUICK), (A, QUICK)], &[]);
    let (_, totals) = p.plugin_totals();
    let names: Vec<&str> = totals.iter().map(|t| t.plugin.as_str()).collect();
    assert_eq!(names, ["browser", "distroav", "core"]);
}

#[test]
fn the_totals_survive_a_disable_a_video_reset_and_a_removed_source() {
    let host = Sim::new();
    let p = profiler(&host);
    let one = |p: &SourceProfiler| {
        frame(p, &host, &[(A, QUICK)], &[Pass(A, MS, vec![])]);
    };
    one(&p);
    one(&p);
    // Off: the disabling collection still collects, then drops the samples.
    p.enable(false);
    one(&p);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, MS, vec![])]);
    assert_eq!(p.plugin_totals().0, 2);

    // On again, a video reset (Apply in Settings), a removed source.
    p.enable(true);
    one(&p);
    one(&p);
    p.reset_video(60, 1, &host);
    one(&p);
    one(&p);
    p.delete_source(A, &host);
    one(&p);
    one(&p);
    let (frames, totals) = p.plugin_totals();
    assert_eq!(frames, 5);
    assert_eq!(totals, [total("distroav", 5 * MS, MS, 5 * QUICK, 0)]);
}

#[test]
fn free_writes_the_block_once_and_clears_the_totals() {
    let host = Sim::new();
    let p = profiler(&host);
    three_frames(&p, &host);
    let (frames, totals) = p.plugin_totals();
    let expected = totals_lines(frames, &totals);
    assert!(!expected.is_empty());
    p.free(&host);
    assert_eq!(host.info(), expected);
    assert_eq!(p.plugin_totals(), (0, Vec::new()));
    p.free(&host);
    assert!(host.info().is_empty(), "a second free writes nothing");
}

#[test]
fn no_block_when_the_profiler_was_never_on() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    p.free(&host);
    assert!(host.info().is_empty());
}

#[test]
fn no_late_frames_without_a_frame_rate() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    p.enable(true);
    frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    let (frames, totals) = p.plugin_totals();
    assert_eq!(frames, 1);
    assert_eq!(totals, [total("distroav", 20 * MS, 20 * MS, 20 * MS, 0)]);
}
