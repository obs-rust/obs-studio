//! Tier 1: a profiling run that a client starts and stops, and its
//! results (#5939, for obs-websocket, obs-mcp and the Plugin Manager).
//!
//! The graphics loop runs as `obs_graphics_thread_loop` does: ticks, render
//! passes, collection. A frame's sample is collected one frame later, so
//! the totals of frame `n` count from the collection of frame `n + 1`. The
//! clock is scripted: every `now_ns` read is listed in call order.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    Handle, Host, PluginTotal, RangeData, RunEnd, RunResults, RunStatus, SourceLabel,
    SourceProfiler, SourceTotal, results_json, run_ended_line, run_started_line, status_json,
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
    finished: Cell<usize>,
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
            finished: Cell::new(0),
        }
    }

    /// Scripts the next clock read `after` ns from the last one.
    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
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
    fn run_finished(&self) {
        self.finished.set(self.finished.get() + 1);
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

/// A profiler at 60 fps (a limit of 16.6 ms), with the setting off.
fn profiler(host: &Sim) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    p
}

fn plugin(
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

fn source(
    name: &str,
    plugin: &str,
    render_sum: u64,
    render_max: u64,
    tick_sum: u64,
    removed: bool,
) -> SourceTotal {
    SourceTotal {
        name: name.to_owned(),
        plugin: plugin.to_owned(),
        render_sum,
        render_max,
        tick_sum,
        late_frames: 0,
        removed,
        ..SourceTotal::default()
    }
}

/// A frame of A (2 ms) and B (1 ms).
fn ab(p: &SourceProfiler, host: &Sim) {
    frame(
        p,
        host,
        &[(A, QUICK), (B, QUICK)],
        &[Pass(A, 2 * MS, vec![]), Pass(B, MS, vec![])],
    );
}

#[test]
fn the_json_has_the_keys_of_the_issue() {
    assert_eq!(
        status_json(&RunStatus {
            active: true,
            gpu: false,
            frames: 3,
            seconds_left: Some(9),
        }),
        r#"{"active":true,"gpu":false,"frames":3,"seconds_left":9}"#
    );
    assert_eq!(
        status_json(&RunStatus::default()),
        r#"{"active":false,"gpu":false,"frames":0,"seconds_left":null}"#
    );
    let results = RunResults {
        active: false,
        frames: 2,
        plugins: vec![plugin("distroav", 6 * MS, 4 * MS, 2 * QUICK, 1)],
        sources: vec![SourceTotal {
            name: "Cam \"2\"\\\n".to_owned(),
            plugin: "distroav".to_owned(),
            render_sum: 6 * MS,
            render_max: 4 * MS,
            tick_sum: 2 * QUICK,
            late_frames: 1,
            removed: true,
            ..SourceTotal::default()
        }],
        ..RunResults::default()
    };
    assert_eq!(
        results_json(&results),
        concat!(
            r#"{"active":false,"frames":2,"plugins":[{"plugin":"distroav","render_avg_ns":3000000,"#,
            r#""render_max_ns":4000000,"tick_avg_ns":100000,"late_frames":1}],"sources":[{"name":"Cam \"2\"\\\n","#,
            r#""plugin":"distroav","render_avg_ns":3000000,"render_max_ns":4000000,"tick_avg_ns":100000,"#,
            r#""late_frames":1,"removed":true}]}"#
        )
    );
    assert_eq!(
        results_json(&RunResults::default()),
        r#"{"active":false,"frames":0,"plugins":[],"sources":[]}"#
    );
}

#[test]
fn a_run_turns_the_profiler_on_and_has_its_own_totals() {
    let host = Sim::new();
    let p = profiler(&host);
    assert!(p.run_start(false, 0, &host));
    for _ in 0..4 {
        ab(&p, &host);
    }
    let results = p.run_results();
    assert!(results.active);
    assert_eq!(results.frames, 3, "the first frame has no collected sample");
    assert_eq!(
        results.plugins,
        [
            plugin("distroav", 6 * MS, 2 * MS, 3 * QUICK, 0),
            plugin("browser", 3 * MS, MS, 3 * QUICK, 0),
        ]
    );
    assert_eq!(
        results.sources,
        [
            source("Camera 2", "distroav", 6 * MS, 2 * MS, 3 * QUICK, false),
            source("Overlay", "browser", 3 * MS, MS, 3 * QUICK, false),
        ]
    );
    // The session totals of #5936 count the same frames.
    assert_eq!(p.plugin_totals().0, 3);
}

#[test]
fn stop_keeps_the_results_and_a_restart_drops_them() {
    let host = Sim::new();
    let p = profiler(&host);
    p.run_start(false, 0, &host);
    for _ in 0..3 {
        ab(&p, &host);
    }
    p.run_stop(&host);
    ab(&p, &host);
    let stopped = p.run_results();
    assert!(!stopped.active);
    assert_eq!(stopped.frames, 2, "the stop ends the run at once");
    assert!(!p.is_enabled(), "the setting is off: the profiler went off");
    ab(&p, &host);
    assert_eq!(p.run_results(), stopped, "results stay after the stop");

    assert!(p.run_start(false, 0, &host));
    assert_eq!(
        p.run_results(),
        RunResults {
            active: true,
            fps_num: 60,
            fps_den: 1,
            ..RunResults::default()
        }
    );
    ab(&p, &host);
    ab(&p, &host);
    assert_eq!(p.run_results().frames, 1);
    // The session totals keep every profiled frame.
    assert_eq!(p.plugin_totals().0, 4);
}

#[test]
fn a_timed_run_ends_after_its_frames_and_signals() {
    let host = Sim::new();
    let p = profiler(&host);
    assert!(p.run_start(false, 1, &host));
    assert_eq!(
        p.run_status(),
        RunStatus {
            active: true,
            gpu: false,
            frames: 0,
            seconds_left: Some(1),
        }
    );
    let mut frames = 0;
    while p.run_status().active {
        ab(&p, &host);
        frames += 1;
        assert!(frames < 100, "the run did not end");
    }
    // One frame without a collected sample, then 60 at 60 fps.
    assert_eq!(frames, 61);
    assert_eq!(host.finished.get(), 1);
    assert_eq!(
        p.run_status(),
        RunStatus {
            active: false,
            gpu: false,
            frames: 60,
            seconds_left: None,
        }
    );
    assert!(!p.is_enabled(), "the setting is off");
    ab(&p, &host);
    assert_eq!(p.run_results().frames, 60);
    assert_eq!(host.finished.get(), 1, "one signal");
}

#[test]
fn seconds_left_rounds_up() {
    let host = Sim::new();
    let p = profiler(&host);
    p.run_start(false, 2, &host);
    for _ in 0..62 {
        ab(&p, &host);
    }
    // 61 of 120 frames: 59 left, part of a second.
    assert_eq!(p.run_status().seconds_left, Some(1));
}

#[test]
fn a_duration_needs_a_frame_rate() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    assert!(!p.run_start(false, 10, &host));
    assert!(!p.run_status().active);
    assert!(p.run_start(false, 0, &host), "without a duration it starts");
}

#[test]
fn the_setting_and_a_run_keep_the_profiler_on_together() {
    let host = Sim::new();
    let p = profiler(&host);
    p.enable(true);
    ab(&p, &host);
    p.run_start(false, 0, &host);
    ab(&p, &host);
    p.run_stop(&host);
    ab(&p, &host);
    assert!(p.is_enabled(), "the setting still asks for it");

    p.run_start(false, 0, &host);
    p.enable(false);
    ab(&p, &host);
    ab(&p, &host);
    assert!(p.is_enabled(), "the run still asks for it");
    p.run_stop(&host);
    ab(&p, &host);
    assert!(!p.is_enabled(), "back to the setting");
}

#[test]
fn a_run_can_ask_for_gpu_time() {
    let host = Sim::new();
    let p = profiler(&host);
    p.enable(true);
    ab(&p, &host);
    assert!(!p.is_gpu_enabled());
    p.run_start(true, 0, &host);
    ab(&p, &host);
    assert!(p.is_gpu_enabled());
    assert!(p.run_status().gpu);
    p.run_stop(&host);
    ab(&p, &host);
    ab(&p, &host);
    assert!(p.is_enabled(), "the setting keeps the CPU profiler");
    assert!(!p.is_gpu_enabled(), "the setting has no GPU time");
}

#[test]
fn a_removed_source_keeps_its_line() {
    let host = Sim::new();
    let p = profiler(&host);
    p.run_start(false, 0, &host);
    ab(&p, &host);
    ab(&p, &host);
    p.delete_source(A, &host);
    frame(&p, &host, &[(B, QUICK)], &[Pass(B, MS, vec![])]);
    frame(&p, &host, &[(B, QUICK)], &[Pass(B, MS, vec![])]);
    let results = p.run_results();
    assert_eq!(
        results.sources,
        [
            source("Overlay", "browser", 3 * MS, MS, 3 * QUICK, false),
            source("Camera 2", "distroav", 2 * MS, 2 * MS, QUICK, true),
        ]
    );
}

#[test]
fn free_ends_a_run() {
    let host = Sim::new();
    let p = profiler(&host);
    p.run_start(false, 0, &host);
    ab(&p, &host);
    ab(&p, &host);
    p.free(&host);
    assert!(!p.run_status().active);
    assert!(!p.is_enabled());
}

// The run's start and end lines in the log (#5956): with the setting gone,
// they show when the profiler ran and what it measured.

#[test]
fn the_run_lines_name_the_duration_and_what_is_measured() {
    assert_eq!(
        run_started_line(false, 0),
        "Source profiler run: started (until stopped, CPU)"
    );
    assert_eq!(
        run_started_line(true, 300),
        "Source profiler run: started (300 s, CPU and GPU)"
    );
    assert_eq!(
        run_ended_line(RunEnd::Stopped, 120),
        "Source profiler run: stopped after 120 profiled frames"
    );
    assert_eq!(
        run_ended_line(RunEnd::Finished, 60),
        "Source profiler run: finished after 60 profiled frames"
    );
    assert_eq!(
        run_ended_line(RunEnd::Shutdown, 5),
        "Source profiler run: stopped at shutdown after 5 profiled frames"
    );
}

#[test]
fn start_and_stop_write_their_lines_once() {
    let host = Sim::new();
    let p = profiler(&host);
    assert!(p.run_start(false, 0, &host));
    ab(&p, &host);
    ab(&p, &host);
    p.run_stop(&host);
    p.run_stop(&host);
    assert_eq!(
        *host.info.borrow(),
        [
            "Source profiler run: started (until stopped, CPU)",
            "Source profiler run: stopped after 1 profiled frames",
        ],
        "a second stop writes nothing"
    );
}

#[test]
fn a_start_that_fails_writes_nothing() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    assert!(!p.run_start(true, 10, &host), "no frame rate");
    assert!(host.info.borrow().is_empty());
}

#[test]
fn a_timed_run_writes_its_finished_line() {
    let host = Sim::new();
    let p = profiler(&host);
    assert!(p.run_start(true, 1, &host));
    while p.run_status().active {
        ab(&p, &host);
    }
    assert_eq!(
        *host.info.borrow(),
        [
            "Source profiler run: started (1 s, CPU and GPU)",
            "Source profiler run: finished after 60 profiled frames",
        ]
    );
}

#[test]
fn shutdown_ends_an_active_run_before_the_totals_block() {
    let host = Sim::new();
    let p = profiler(&host);
    p.run_start(false, 0, &host);
    ab(&p, &host);
    ab(&p, &host);
    host.info.borrow_mut().clear();
    p.free(&host);
    let info = host.info.borrow();
    assert_eq!(
        info.first().map(String::as_str),
        Some("Source profiler run: stopped at shutdown after 1 profiled frames")
    );
    assert!(
        info.get(1)
            .is_some_and(|l| l.starts_with("Source profiler: plugin totals")),
        "then the totals block: {info:?}"
    );
}
