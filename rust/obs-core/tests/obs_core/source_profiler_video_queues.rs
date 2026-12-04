//! Tier 1: the video frame queues of async sources in a profiler run and
//! the session totals (#5992). After each tick the profiler reads the
//! source's queue counters (`obs_source_profiler_async_counters`): the
//! frames queued when pacing last looked, and running totals of the frames
//! output, dropped by pacing and refused with a full queue. A collection
//! counts the queued frames and the differences to the frame before; the
//! drawn frames are the changes of `last_async_ts`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    AsyncCounters, Handle, Host, PluginTotal, QueueTotal, RangeData, RunResults, SourceLabel,
    SourceProfiler, SourceTotal, results_json, totals_lines,
};

const A: Handle = 0x2000;
const B: Handle = 0x3000;
const C: Handle = 0x4000;

const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock, the labels, and each async source's counters and
/// last drawn timestamp.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    counters: RefCell<BTreeMap<Handle, AsyncCounters>>,
    drawn: RefCell<BTreeMap<Handle, u64>>,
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
                (A, label("Camera 2", Some("distroav"))),
                (B, label("Overlay", Some("browser"))),
                (C, label("Camera 3", Some("distroav"))),
            ]),
            counters: RefCell::new(BTreeMap::new()),
            drawn: RefCell::new(BTreeMap::new()),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    /// The counters of an async source and its last drawn frame.
    fn set(
        &self,
        source: Handle,
        queued: u32,
        received: u32,
        dropped: u32,
        refused: u32,
        drawn: u64,
    ) {
        self.counters.borrow_mut().insert(
            source,
            AsyncCounters {
                queued,
                received,
                dropped,
                refused,
            },
        );
        self.drawn.borrow_mut().insert(source, drawn);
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
    fn is_async_video(&self, source: Handle) -> bool {
        self.counters.borrow().contains_key(&source)
    }
    fn last_async_ts(&self, source: Handle) -> u64 {
        self.drawn.borrow().get(&source).copied().unwrap_or(0)
    }
    fn async_counters(&self, source: Handle) -> Option<AsyncCounters> {
        self.counters.borrow().get(&source).copied()
    }
    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels.get(&source).cloned().unwrap_or_default()
    }
}

/// One frame: the ticks (no render passes), then the collection.
fn frame(p: &SourceProfiler, host: &Sim, ticks: &[Handle]) {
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
    p.render_end(host);
    p.frame_collect(host);
}

/// A profiler at 60 fps with a run started.
fn run(host: &Sim) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    assert!(p.run_start(false, 0, host));
    p
}

fn source<'a>(results: &'a RunResults, name: &str) -> &'a SourceTotal {
    results
        .sources
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{name} is in the results"))
}

fn plugin<'a>(plugins: &'a [PluginTotal], name: &str) -> &'a PluginTotal {
    plugins
        .iter()
        .find(|p| p.plugin == name)
        .unwrap_or_else(|| panic!("{name} is in the totals"))
}

/// Four frames of A and C (async, distroav) and B (browser). The counters
/// before the run (1000 output, 50 dropped, 7 refused for A) do not count.
fn four_frames(p: &SourceProfiler, host: &Sim) {
    let all = [A, B, C];
    host.set(A, 2, 1000, 50, 7, 100);
    host.set(C, 1, 0, 0, 0, 10);
    frame(p, host, &all);
    host.set(A, 4, 1002, 51, 7, 200);
    host.set(C, 3, 1, 0, 1, 20);
    frame(p, host, &all);
    host.set(A, 1, 1003, 51, 9, 200);
    host.set(C, 2, 2, 2, 1, 30);
    frame(p, host, &all);
    host.set(A, 0, 1004, 51, 9, 300);
    host.set(C, 0, 3, 2, 1, 30);
    frame(p, host, &all);
}

#[test]
fn a_run_counts_the_queue_of_each_async_source() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    // Frames 1 to 3 are collected, each one frame later.
    let r = p.run_results();
    assert_eq!(r.frames, 3);
    assert_eq!(
        source(&r, "Camera 2").queue,
        Some(QueueTotal {
            frames: 3,
            queued_sum: 7,
            queued_max: 4,
            received: 3,
            rendered: 1,
            dropped: 1,
            refused: 2,
        })
    );
    assert_eq!(
        source(&r, "Camera 3").queue,
        Some(QueueTotal {
            frames: 3,
            queued_sum: 6,
            queued_max: 3,
            received: 2,
            rendered: 2,
            dropped: 2,
            refused: 1,
        })
    );
    // A source without a frame queue has none.
    assert_eq!(source(&r, "Overlay").queue, None);
    // A plugin: the highest queue of its sources, their drops summed.
    assert_eq!(
        plugin(&r.plugins, "distroav").queue,
        Some(QueueTotal {
            queued_max: 4,
            dropped: 3,
            refused: 3,
            ..QueueTotal::default()
        })
    );
    assert_eq!(plugin(&r.plugins, "browser").queue, None);
    // The session totals count the same frames.
    let (_, totals) = p.plugin_totals();
    assert_eq!(
        plugin(&totals, "distroav").queue,
        Some(QueueTotal {
            queued_max: 4,
            dropped: 3,
            refused: 3,
            ..QueueTotal::default()
        })
    );
}

#[test]
fn the_json_has_the_queue_of_async_sources_only() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    let json = results_json(&p.run_results());
    // 7 queued over 3 frames; 3 output and 1 drawn in 3 frames at 60 fps.
    assert!(
        json.contains(concat!(
            r#""late_frames":0,"queue_avg_milli":2333,"queue_max":4,"dropped_frames":1,"#,
            r#""refused_frames":2,"input_fps_milli":60000,"rendered_fps_milli":20000,"removed":false}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(r#""plugin":"distroav","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":"#),
        "{json}"
    );
    assert!(
        json.contains(r#""late_frames":0,"queue_max":4,"dropped_frames":3,"refused_frames":3}"#),
        "{json}"
    );
    let overlay = json
        .split(r#"{"name":"Overlay""#)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the overlay row");
    assert!(!overlay.contains("queue"), "{overlay}");
}

#[test]
fn the_counters_wrap_at_2_32() {
    let host = Sim::new();
    let p = run(&host);
    host.set(A, 0, u32::MAX - 1, u32::MAX - 1, u32::MAX, 1);
    frame(&p, &host, &[A]);
    host.set(A, 0, u32::MAX, u32::MAX, 0, 1);
    frame(&p, &host, &[A]);
    host.set(A, 0, 1, 1, 2, 1);
    frame(&p, &host, &[A]);
    host.set(A, 0, 1, 1, 2, 1);
    frame(&p, &host, &[A]);
    let queue = source(&p.run_results(), "Camera 2").queue.expect("a queue");
    assert_eq!((queue.received, queue.dropped, queue.refused), (3, 3, 3));
}

#[test]
fn a_removed_source_keeps_its_queue() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    p.delete_source(A, &host);
    host.set(C, 0, 4, 2, 1, 40);
    frame(&p, &host, &[B, C]);
    let r = p.run_results();
    let camera = source(&r, "Camera 2");
    assert!(camera.removed);
    assert_eq!(camera.queue.map(|q| q.dropped), Some(1));
    assert_eq!(source(&r, "Camera 3").queue.map(|q| q.frames), Some(4));
}

#[test]
fn a_run_without_async_sources_has_no_queue_fields() {
    let host = Sim::new();
    let p = run(&host);
    for _ in 0..3 {
        frame(&p, &host, &[B]);
    }
    let json = results_json(&p.run_results());
    assert!(!json.contains("queue"), "{json}");
    assert!(!json.contains("dropped"), "{json}");
}

#[test]
fn the_totals_block_names_dropped_and_refused_frames() {
    let with = |dropped: u64, refused: u64| PluginTotal {
        plugin: "distroav".to_owned(),
        render_sum: 4 * MS,
        render_max: 2 * MS,
        tick_sum: 4 * QUICK,
        late_frames: 1,
        queue: Some(QueueTotal {
            queued_max: 5,
            dropped,
            refused,
            ..QueueTotal::default()
        }),
        ..PluginTotal::default()
    };
    assert_eq!(
        totals_lines(4, &[with(12, 3)])[1],
        "  distroav: render 1.00 ms per frame (max 2.00 ms), tick 0.10 ms per frame, 1 late frame, 12 dropped and 3 refused frames"
    );
    assert_eq!(
        totals_lines(4, &[with(1, 0)])[1],
        "  distroav: render 1.00 ms per frame (max 2.00 ms), tick 0.10 ms per frame, 1 late frame, 1 dropped and 0 refused frames"
    );
    // Nothing dropped or refused: the line is as before.
    assert_eq!(
        totals_lines(4, &[with(0, 0)])[1],
        "  distroav: render 1.00 ms per frame (max 2.00 ms), tick 0.10 ms per frame, 1 late frame"
    );
}
