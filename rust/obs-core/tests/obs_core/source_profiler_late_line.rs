//! Tier 1: the log line that names a source that took longer than one
//! frame, and its plugin (#5903, step 1b of #4513).
//!
//! The graphics loop runs as `obs_graphics_thread_loop` does: ticks, render
//! passes, collection. A frame's sample is collected one frame later, so
//! the line for frame `n` comes at the collection of frame `n + 1`. The
//! clock is scripted: every `now_ns` read is listed in call order.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    Handle, Host, LATE_WINDOW_SECONDS, RangeData, SourceLabel, SourceProfiler, late_line,
};

const SCENE: Handle = 0x1000;
const A: Handle = 0x2000;
const B: Handle = 0x3000;

const MS: u64 = 1_000_000;

/// A scripted clock, the label of each source, and the lines written.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    label_reads: RefCell<Vec<Handle>>,
    lines: RefCell<Vec<String>>,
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
            ]),
            label_reads: RefCell::new(Vec::new()),
            lines: RefCell::new(Vec::new()),
        }
    }

    /// Scripts the next clock read `after` ns from the last one.
    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    fn lines(&self) -> Vec<String> {
        std::mem::take(&mut *self.lines.borrow_mut())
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
        self.label_reads.borrow_mut().push(source);
        self.labels.get(&source).cloned().unwrap_or_default()
    }
    fn warn_late(&self, line: &str) {
        self.lines.borrow_mut().push(line.to_owned());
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

const QUICK: u64 = MS / 10;

#[test]
fn the_line_names_the_source_its_plugin_the_phase_and_the_limit() {
    let label = SourceLabel {
        name: "Camera 2".to_owned(),
        plugin: Some("distroav".to_owned()),
    };
    assert_eq!(
        late_line(&label, "video_render", 41_234_567, 16_666_666, 0),
        "Source 'Camera 2' (plugin: distroav) took 41.2 ms in video_render (limit 16.6 ms)"
    );
    let core = SourceLabel {
        name: "Scene".to_owned(),
        plugin: None,
    };
    assert_eq!(
        late_line(&core, "video_tick", 33_399_999, 33_333_333, 3599),
        "Source 'Scene' (plugin: core) took 33.3 ms in video_tick (limit 33.3 ms) \
         (3599 more times since the last line)"
    );
}

#[test]
fn a_slow_render_writes_one_line() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, QUICK, vec![])]);
    assert_eq!(
        host.lines(),
        ["Source 'Camera 2' (plugin: distroav) took 20.0 ms in video_render (limit 16.6 ms)"]
    );
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, QUICK, vec![])]);
    assert!(host.lines().is_empty(), "a quick frame writes nothing");
}

#[test]
fn a_scene_with_a_slow_item_names_the_item_not_the_scene() {
    let host = Sim::new();
    let p = profiler(&host);
    let scene = || {
        Pass(
            SCENE,
            MS,
            vec![Pass(A, 20 * MS, vec![]), Pass(B, MS, vec![])],
        )
    };
    frame(
        &p,
        &host,
        &[(SCENE, QUICK), (A, QUICK), (B, QUICK)],
        &[scene()],
    );
    frame(&p, &host, &[(SCENE, QUICK), (A, QUICK), (B, QUICK)], &[]);
    assert_eq!(
        host.lines(),
        ["Source 'Camera 2' (plugin: distroav) took 20.0 ms in video_render (limit 16.6 ms)"]
    );
}

#[test]
fn the_passes_of_a_frame_are_summed() {
    let host = Sim::new();
    let p = profiler(&host);
    // Two passes of 10 ms (program and preview): 20 ms in the frame.
    let passes = [Pass(A, 10 * MS, vec![]), Pass(A, 10 * MS, vec![])];
    frame(&p, &host, &[(A, QUICK)], &passes);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert_eq!(
        host.lines(),
        ["Source 'Camera 2' (plugin: distroav) took 20.0 ms in video_render (limit 16.6 ms)"]
    );
}

#[test]
fn a_slow_tick_writes_a_video_tick_line() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(&p, &host, &[(B, QUICK)], &[]);
    frame(&p, &host, &[(B, 30 * MS)], &[]);
    frame(&p, &host, &[(B, QUICK)], &[]);
    assert_eq!(
        host.lines(),
        ["Source 'Overlay' (plugin: browser) took 30.0 ms in video_tick (limit 16.6 ms)"]
    );
}

#[test]
fn a_source_with_no_owner_is_core() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(&p, &host, &[(SCENE, 20 * MS)], &[]);
    frame(&p, &host, &[(SCENE, QUICK)], &[]);
    assert_eq!(
        host.lines(),
        ["Source 'Scene' (plugin: core) took 20.0 ms in video_tick (limit 16.6 ms)"]
    );
}

#[test]
fn the_label_is_read_once_while_the_source_is_ticked() {
    let host = Sim::new();
    let p = profiler(&host);
    for _ in 0..5 {
        frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    }
    assert_eq!(*host.label_reads.borrow(), [A]);
}

#[test]
fn one_line_a_minute_with_the_count_of_the_others() {
    let host = Sim::new();
    let p = profiler(&host);
    let window = LATE_WINDOW_SECONDS * 60;
    // Slow on every frame: the first frame's line, then nothing for a
    // minute of frames, then a line with the count in between.
    for _ in 0..=window {
        frame(&p, &host, &[(A, QUICK)], &[Pass(A, 20 * MS, vec![])]);
    }
    assert_eq!(host.lines().len(), 1, "one line in the first minute");
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, 20 * MS, vec![])]);
    assert_eq!(
        host.lines(),
        [format!(
            "Source 'Camera 2' (plugin: distroav) took 20.0 ms in video_render (limit 16.6 ms) \
             ({} more times since the last line)",
            window - 1
        )]
    );
}

#[test]
fn tick_and_render_are_limited_apart() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    let lines = host.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].ends_with("in video_tick (limit 16.6 ms)"),
        "{lines:?}"
    );
    assert!(
        lines[1].ends_with("in video_render (limit 16.6 ms)"),
        "{lines:?}"
    );
}

#[test]
fn a_removed_source_starts_a_new_window() {
    let host = Sim::new();
    let p = profiler(&host);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert_eq!(host.lines().len(), 1);
    p.delete_source(A, &host);
    // A new source at the same address.
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert_eq!(host.lines().len(), 1, "no window left from the old source");
}

#[test]
fn nothing_under_the_limit_while_off_or_without_a_frame_rate() {
    let host = Sim::new();
    let p = profiler(&host);
    let limit = 16_666_666;
    frame(&p, &host, &[(A, limit)], &[Pass(A, limit, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert!(host.lines().is_empty(), "exactly the limit is not over it");

    p.enable(false);
    frame(&p, &host, &[(A, QUICK)], &[]);
    frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert!(host.lines().is_empty(), "off");

    let p = SourceProfiler::new();
    p.enable(true);
    frame(&p, &host, &[(A, 20 * MS)], &[Pass(A, 20 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert!(host.lines().is_empty(), "no reset_video, no limit");
}

#[test]
fn reset_video_sets_the_limit_and_the_window() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    p.reset_video(30000, 1001, &host);
    p.enable(true);
    frame(&p, &host, &[(A, QUICK)], &[Pass(A, 40 * MS, vec![])]);
    frame(&p, &host, &[(A, QUICK)], &[]);
    assert_eq!(
        host.lines(),
        ["Source 'Camera 2' (plugin: distroav) took 40.0 ms in video_render (limit 33.3 ms)"]
    );
}
