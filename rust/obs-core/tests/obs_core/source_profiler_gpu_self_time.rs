//! Tier 1: GPU self time (#5957). A GPU timer covers everything drawn
//! inside its render pass, so a pass's self time is its timer minus the
//! timers of the passes drawn directly inside it, read at collection one
//! frame later. The run results, the session totals and the totals block
//! carry it per source and per plugin, counted over the frames that have
//! a GPU value.
//!
//! The host's timers behave like the backends' (#5924, #5927): the value
//! of a pass is its own GPU work plus the work of the passes inside it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use obs_core::source_profiler::{
    Handle, Host, PluginTotal, RangeData, RunResults, SourceLabel, SourceProfiler, SourceTotal,
    results_json, totals_lines,
};

const SCENE: Handle = 0x1000;
const A: Handle = 0x2000;
const B: Handle = 0x3000;
const C: Handle = 0x4000;

const MS: u64 = 1_000_000;
const US: u64 = 1_000;
const QUICK: u64 = MS / 10;

/// A scripted clock, GPU timers with scripted data, and the labels.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    next_handle: Cell<Handle>,
    /// `timer_create` returns NULL (as on Metal).
    null_timers: Cell<bool>,
    /// The data of each timer, set when its pass ends.
    data: RefCell<HashMap<Handle, Option<u64>>>,
    destroyed: RefCell<HashSet<Handle>>,
    disjoint: Cell<bool>,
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
            next_handle: Cell::new(0x9000),
            null_timers: Cell::new(false),
            data: RefCell::new(HashMap::new()),
            destroyed: RefCell::new(HashSet::new()),
            disjoint: Cell::new(false),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    fn handle(&self) -> Handle {
        let h = self.next_handle.get();
        self.next_handle.set(h + 0x10);
        h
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
        if self.null_timers.get() {
            return 0;
        }
        self.handle()
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, timer: Handle) -> Option<u64> {
        assert!(
            !self.destroyed.borrow().contains(&timer),
            "timer {timer:#x} read after it was destroyed"
        );
        self.data.borrow().get(&timer).copied().flatten()
    }
    fn timer_destroy(&self, timer: Handle) {
        assert!(
            self.destroyed.borrow_mut().insert(timer),
            "timer {timer:#x} destroyed twice"
        );
    }
    fn range_create(&self) -> Handle {
        self.handle()
    }
    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}
    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData {
            disjoint: self.disjoint.get(),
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
    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels.get(&source).cloned().unwrap_or_default()
    }
}

/// What a pass's timer reports.
#[derive(Clone, Copy)]
enum Report {
    /// Its own work plus the work of the passes inside it.
    Work,
    /// No data (the query is not ready or failed).
    Nothing,
    /// This value, whatever the work.
    Value(u64),
}

/// A render pass: the source, its CPU time, its own GPU work, what its
/// timer reports, and the passes inside it.
struct Pass(Handle, u64, u64, Report, Vec<Pass>);

/// A pass with timer data.
fn pass(source: Handle, cpu: u64, gpu: u64, inside: Vec<Pass>) -> Pass {
    Pass(source, cpu, gpu, Report::Work, inside)
}

/// Draws a pass and returns its GPU work, the passes inside included.
fn render(p: &SourceProfiler, host: &Sim, pass: &Pass) -> u64 {
    let Pass(source, cpu, gpu, report, inside) = pass;
    if p.is_enabled() {
        host.after(0);
    }
    let Some((start, timer)) = p.source_render_begin(host) else {
        return 0;
    };
    let work = gpu + inside.iter().map(|c| render(p, host, c)).sum::<u64>();
    host.after(*cpu);
    if timer != 0 {
        let value = match report {
            Report::Work => Some(work),
            Report::Nothing => None,
            Report::Value(v) => Some(*v),
        };
        host.data.borrow_mut().insert(timer, value);
    }
    p.source_render_end(*source, start, timer, host);
    work
}

/// One frame: the ticks, the passes, the collection.
fn frame(p: &SourceProfiler, host: &Sim, ticks: &[Handle], passes: &[Pass]) {
    p.frame_begin();
    for &source in ticks {
        if p.is_enabled() {
            host.after(0);
            host.after(QUICK);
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

/// A profiler at 60 fps with a GPU run started.
fn gpu_run(host: &Sim) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    assert!(p.run_start(true, 0, host));
    p
}

/// The scene (0.2 ms of its own) with A (3 ms) and B (1 ms) inside.
fn scene_ab() -> Vec<Pass> {
    vec![pass(
        SCENE,
        MS,
        200 * US,
        vec![pass(A, 2 * MS, 3 * MS, vec![]), pass(B, MS / 2, MS, vec![])],
    )]
}

const ALL: [Handle; 3] = [SCENE, A, B];

/// `(gpu_frames, gpu_sum, gpu_max)` of a source in the results.
fn source_gpu(results: &RunResults, source: &str) -> (u64, u64, u64) {
    let s = results
        .sources
        .iter()
        .find(|s| s.name == source)
        .unwrap_or_else(|| panic!("{source} is in the results"));
    (s.gpu_frames, s.gpu_sum, s.gpu_max)
}

/// `(gpu_frames, gpu_sum, gpu_max)` of a plugin.
fn plugin_gpu(plugins: &[PluginTotal], plugin: &str) -> (u64, u64, u64) {
    let t = plugins
        .iter()
        .find(|t| t.plugin == plugin)
        .unwrap_or_else(|| panic!("{plugin} is in the totals"));
    (t.gpu_frames, t.gpu_sum, t.gpu_max)
}

#[test]
fn a_scene_gets_its_own_gpu_time_without_its_sources() {
    let host = Sim::new();
    let p = gpu_run(&host);
    for _ in 0..3 {
        frame(&p, &host, &ALL, &scene_ab());
    }
    // Frames 1 and 2 are collected (each one frame later).
    let r = p.run_results();
    assert_eq!(r.frames, 2);
    assert_eq!(source_gpu(&r, "Scene"), (2, 400 * US, 200 * US));
    assert_eq!(source_gpu(&r, "Camera 2"), (2, 6 * MS, 3 * MS));
    assert_eq!(source_gpu(&r, "Overlay"), (2, 2 * MS, MS));
    assert_eq!(plugin_gpu(&r.plugins, "core"), (2, 400 * US, 200 * US));
    assert_eq!(plugin_gpu(&r.plugins, "distroav"), (2, 6 * MS, 3 * MS));
    assert_eq!(plugin_gpu(&r.plugins, "browser"), (2, 2 * MS, MS));
    // The session totals count the same frames.
    let (_, totals) = p.plugin_totals();
    assert_eq!(plugin_gpu(&totals, "core"), (2, 400 * US, 200 * US));
    assert_eq!(plugin_gpu(&totals, "distroav"), (2, 6 * MS, 3 * MS));
}

#[test]
fn passes_of_one_plugin_add_up_per_frame() {
    let host = Sim::new();
    let p = gpu_run(&host);
    // A is drawn twice, C (the same plugin) once.
    let passes = || {
        vec![pass(
            SCENE,
            MS,
            0,
            vec![
                pass(A, MS, 2 * MS, vec![]),
                pass(A, MS, MS, vec![]),
                pass(C, MS, 500 * US, vec![]),
            ],
        )]
    };
    frame(&p, &host, &[SCENE, A, C], &passes());
    frame(&p, &host, &[SCENE, A, C], &passes());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Camera 2"), (1, 3 * MS, 3 * MS));
    assert_eq!(source_gpu(&r, "Camera 3"), (1, 500 * US, 500 * US));
    assert_eq!(
        plugin_gpu(&r.plugins, "distroav"),
        (1, 3_500 * US, 3_500 * US)
    );
    assert_eq!(source_gpu(&r, "Scene"), (1, 0, 0));
}

#[test]
fn a_pass_inside_a_pass_of_its_own_source_counts_once() {
    let host = Sim::new();
    let p = gpu_run(&host);
    // A filter-like nesting: A's pass draws another pass of A inside.
    let passes = || vec![pass(A, MS, MS, vec![pass(A, MS, 2 * MS, vec![])])];
    frame(&p, &host, &[A], &passes());
    frame(&p, &host, &[A], &passes());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Camera 2"), (1, 3 * MS, 3 * MS));
}

#[test]
fn a_child_without_timer_data_drops_its_parents_frame() {
    let host = Sim::new();
    let p = gpu_run(&host);
    let first = vec![pass(
        SCENE,
        MS,
        200 * US,
        vec![
            pass(A, 2 * MS, 3 * MS, vec![]),
            Pass(B, MS / 2, MS, Report::Nothing, vec![]),
        ],
    )];
    frame(&p, &host, &ALL, &first);
    frame(&p, &host, &ALL, &scene_ab());
    frame(&p, &host, &ALL, &scene_ab());
    let r = p.run_results();
    // Frame 1: B has no value, so neither has the scene; A has one.
    assert_eq!(source_gpu(&r, "Scene"), (1, 200 * US, 200 * US));
    assert_eq!(source_gpu(&r, "Overlay"), (1, MS, MS));
    assert_eq!(source_gpu(&r, "Camera 2"), (2, 6 * MS, 3 * MS));
    assert_eq!(plugin_gpu(&r.plugins, "browser"), (1, MS, MS));
    // The run counts both frames for the CPU columns.
    assert_eq!(r.frames, 2);
}

#[test]
fn a_parent_without_timer_data_keeps_its_children() {
    let host = Sim::new();
    let p = gpu_run(&host);
    let passes = || {
        vec![Pass(
            SCENE,
            MS,
            200 * US,
            Report::Nothing,
            vec![pass(A, 2 * MS, 3 * MS, vec![])],
        )]
    };
    frame(&p, &host, &[SCENE, A], &passes());
    frame(&p, &host, &[SCENE, A], &passes());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Scene"), (0, 0, 0));
    assert_eq!(source_gpu(&r, "Camera 2"), (1, 3 * MS, 3 * MS));
}

#[test]
fn children_over_their_parent_give_zero() {
    let host = Sim::new();
    let p = gpu_run(&host);
    let passes = || {
        vec![Pass(
            SCENE,
            MS,
            0,
            Report::Value(MS),
            vec![pass(A, MS, 3 * MS, vec![])],
        )]
    };
    frame(&p, &host, &[SCENE, A], &passes());
    frame(&p, &host, &[SCENE, A], &passes());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Scene"), (1, 0, 0));
}

#[test]
fn a_child_without_samples_drops_its_parents_frame() {
    let host = Sim::new();
    let p = gpu_run(&host);
    let passes = || {
        vec![pass(
            SCENE,
            MS,
            200 * US,
            vec![pass(C, MS, 2 * MS, vec![]), pass(A, MS, MS, vec![])],
        )]
    };
    // C is new: it is drawn in frame 1 before its first tick.
    frame(&p, &host, &[SCENE, A], &passes());
    frame(&p, &host, &[SCENE, A, C], &passes());
    frame(&p, &host, &[SCENE, A, C], &passes());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Scene"), (1, 200 * US, 200 * US));
    assert_eq!(source_gpu(&r, "Camera 3"), (1, 2 * MS, 2 * MS));
    assert_eq!(source_gpu(&r, "Camera 2"), (2, 2 * MS, MS));
}

#[test]
fn a_removed_source_drops_its_parents_frame_and_its_timer_is_not_read() {
    let host = Sim::new();
    let p = gpu_run(&host);
    frame(&p, &host, &ALL, &scene_ab());
    // Removed before frame 1 is collected: its timers are destroyed.
    p.delete_source(A, &host);
    let without_a = || vec![pass(SCENE, MS, 200 * US, vec![pass(B, MS / 2, MS, vec![])])];
    frame(&p, &host, &[SCENE, B], &without_a());
    frame(&p, &host, &[SCENE, B], &without_a());
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Scene"), (1, 200 * US, 200 * US));
    assert_eq!(source_gpu(&r, "Overlay"), (2, 2 * MS, MS));
}

#[test]
fn a_disjoint_frame_has_no_gpu_value() {
    let host = Sim::new();
    let p = gpu_run(&host);
    frame(&p, &host, &ALL, &scene_ab());
    // Frame 2's collection reads frame 1's range.
    host.disjoint.set(true);
    frame(&p, &host, &ALL, &scene_ab());
    host.disjoint.set(false);
    frame(&p, &host, &ALL, &scene_ab());
    let r = p.run_results();
    assert_eq!(r.frames, 2);
    assert_eq!(source_gpu(&r, "Camera 2"), (1, 3 * MS, 3 * MS));
    assert_eq!(plugin_gpu(&r.plugins, "core"), (1, 200 * US, 200 * US));
}

#[test]
fn a_plugin_frame_needs_a_value_from_each_of_its_sources() {
    let host = Sim::new();
    let p = gpu_run(&host);
    let passes = |c: Report| {
        vec![pass(
            SCENE,
            MS,
            0,
            vec![pass(A, MS, MS, vec![]), Pass(C, MS, MS, c, vec![])],
        )]
    };
    frame(&p, &host, &[SCENE, A, C], &passes(Report::Nothing));
    frame(&p, &host, &[SCENE, A, C], &passes(Report::Work));
    frame(&p, &host, &[SCENE, A, C], &passes(Report::Work));
    let r = p.run_results();
    // Frame 1: A has a value, C has none, so the plugin has none.
    assert_eq!(source_gpu(&r, "Camera 2"), (2, 2 * MS, MS));
    assert_eq!(plugin_gpu(&r.plugins, "distroav"), (1, 2 * MS, 2 * MS));
}

#[test]
fn a_run_without_gpu_and_a_host_without_timers_have_no_gpu_frames() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    assert!(p.run_start(false, 0, &host));
    for _ in 0..3 {
        frame(&p, &host, &ALL, &scene_ab());
    }
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Camera 2"), (0, 0, 0));
    assert!(!results_json(&r).contains("gpu_render"));

    let host = Sim::new();
    host.null_timers.set(true);
    let p = gpu_run(&host);
    for _ in 0..3 {
        frame(&p, &host, &ALL, &scene_ab());
    }
    let r = p.run_results();
    assert_eq!(source_gpu(&r, "Camera 2"), (0, 0, 0));
    assert_eq!(plugin_gpu(&r.plugins, "distroav"), (0, 0, 0));
}

#[test]
fn the_json_has_gpu_fields_only_on_rows_with_gpu_frames() {
    let results = RunResults {
        active: true,
        frames: 4,
        plugins: vec![
            PluginTotal {
                plugin: "distroav".to_owned(),
                render_sum: 8 * MS,
                render_max: 3 * MS,
                tick_sum: 4 * QUICK,
                late_frames: 0,
                gpu_frames: 3,
                gpu_sum: 9 * MS,
                gpu_max: 4 * MS,
                queue: None,
                audio: None,
                audio_filter: None,
                encode: None,
                output: None,
                update: None,
                properties: None,
                gpu_memory: None,
            },
            PluginTotal {
                plugin: "core".to_owned(),
                render_sum: 4 * MS,
                render_max: MS,
                tick_sum: 4 * QUICK,
                ..PluginTotal::default()
            },
        ],
        sources: vec![SourceTotal {
            name: "Camera 2".to_owned(),
            plugin: "distroav".to_owned(),
            render_sum: 8 * MS,
            render_max: 3 * MS,
            tick_sum: 4 * QUICK,
            gpu_frames: 3,
            gpu_sum: 9 * MS,
            gpu_max: 4 * MS,
            ..SourceTotal::default()
        }],
        ..RunResults::default()
    };
    assert_eq!(
        results_json(&results),
        concat!(
            r#"{"active":true,"frames":4,"plugins":["#,
            r#"{"plugin":"distroav","render_avg_ns":2000000,"render_max_ns":3000000,"#,
            r#""gpu_render_avg_ns":3000000,"gpu_render_max_ns":4000000,"tick_avg_ns":100000,"late_frames":0},"#,
            r#"{"plugin":"core","render_avg_ns":1000000,"render_max_ns":1000000,"tick_avg_ns":100000,"late_frames":0}],"#,
            r#""sources":[{"name":"Camera 2","plugin":"distroav","render_avg_ns":2000000,"render_max_ns":3000000,"#,
            r#""gpu_render_avg_ns":3000000,"gpu_render_max_ns":4000000,"tick_avg_ns":100000,"late_frames":0,"removed":false}]}"#
        )
    );
}

#[test]
fn the_totals_block_adds_gpu_time_where_it_was_measured() {
    let totals = [
        PluginTotal {
            plugin: "distroav".to_owned(),
            render_sum: 8 * MS,
            render_max: 3 * MS,
            tick_sum: 4 * QUICK,
            late_frames: 1,
            gpu_frames: 3,
            gpu_sum: 9 * MS,
            gpu_max: 4_567 * US,
            queue: None,
            audio: None,
            audio_filter: None,
            encode: None,
            output: None,
            update: None,
            properties: None,
            gpu_memory: None,
        },
        PluginTotal {
            plugin: "core".to_owned(),
            render_sum: 4 * MS,
            render_max: MS,
            tick_sum: 4 * QUICK,
            ..PluginTotal::default()
        },
    ];
    assert_eq!(
        totals_lines(4, &totals),
        [
            "Source profiler: plugin totals over 4 profiled frames (CPU time, GPU time where measured)",
            "  distroav: render 2.00 ms per frame (max 3.00 ms), gpu render 3.00 ms per frame (max 4.56 ms) over 3 frames, tick 0.10 ms per frame, 1 late frame",
            "  core: render 1.00 ms per frame (max 1.00 ms), tick 0.10 ms per frame, 0 late frames",
        ]
    );
    // Without GPU frames the block is as before.
    assert_eq!(
        totals_lines(4, &totals[1..])[0],
        "Source profiler: plugin totals over 4 profiled frames (CPU time)"
    );
}

/// A run without GPU timing right after a GPU run: GPU timing ends at the
/// next collection, which already counts for the new run. That run must
/// have no GPU time (#5957, found on #5992).
#[test]
fn a_cpu_run_after_a_gpu_run_has_no_gpu_time() {
    let host = Sim::new();
    let p = gpu_run(&host);
    for _ in 0..3 {
        frame(&p, &host, &ALL, &scene_ab());
    }
    p.run_stop(&host);
    assert!(p.run_start(false, 0, &host));
    for _ in 0..3 {
        frame(&p, &host, &ALL, &scene_ab());
    }
    let r = p.run_results();
    assert!(r.frames > 0);
    assert_eq!(source_gpu(&r, "Camera 2"), (0, 0, 0));
    assert_eq!(plugin_gpu(&r.plugins, "distroav"), (0, 0, 0));
    assert!(!results_json(&r).contains("gpu_render"));
}
