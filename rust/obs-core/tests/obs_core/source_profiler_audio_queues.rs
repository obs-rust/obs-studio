//! Tier 1: the audio queues of sources with audio in a profiler run and
//! the session totals (#5996). After each tick the profiler reads the
//! source's audio counters (`obs_source_profiler_audio_counters`): the
//! sample frames buffered after the last mix, the sample rate, and running
//! totals of the audio buffering added because of the source, the sample
//! frames dropped and the audio restarts. A collection counts the buffered
//! audio and the differences to the frame before, times in ns.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    AudioCounters, AudioTotal, Handle, Host, PluginTotal, RangeData, RunResults, SourceLabel,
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
    audio: RefCell<BTreeMap<Handle, AudioCounters>>,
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
            audio: RefCell::new(BTreeMap::new()),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    /// The audio counters of a source at 48 kHz.
    fn set(&self, source: Handle, queued: u32, buffering_ms: u32, dropped: u32, restarts: u32) {
        self.audio.borrow_mut().insert(
            source,
            AudioCounters {
                queued,
                sample_rate: 48_000,
                buffering_ms,
                dropped,
                restarts,
            },
        );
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
    fn audio_counters(&self, source: Handle) -> Option<AudioCounters> {
        self.audio.borrow().get(&source).copied()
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

/// Four frames of A and C (audio, distroav) and B (browser, no audio). The
/// totals before the run (100 ms buffering, 5000 frames dropped and 2
/// restarts for A) do not count.
fn four_frames(p: &SourceProfiler, host: &Sim) {
    let all = [A, B, C];
    host.set(A, 480, 100, 5000, 2);
    host.set(C, 96, 0, 0, 0);
    frame(p, host, &all);
    host.set(A, 960, 120, 5000, 2);
    host.set(C, 192, 0, 0, 0);
    frame(p, host, &all);
    host.set(A, 240, 120, 5480, 3);
    host.set(C, 48, 10, 96, 0);
    frame(p, host, &all);
    host.set(A, 0, 120, 5480, 3);
    host.set(C, 0, 10, 96, 0);
    frame(p, host, &all);
}

const MS_NS: u64 = 1_000_000;

#[test]
fn a_run_counts_the_audio_queue_of_each_source_with_audio() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    // Frames 1 to 3 are collected, each one frame later.
    let r = p.run_results();
    assert_eq!(r.frames, 3);
    // A: 10, 20 and 5 ms buffered; 20 ms buffering added; 480 frames
    // (10 ms) dropped; one restart.
    assert_eq!(
        source(&r, "Camera 2").audio,
        Some(AudioTotal {
            frames: 3,
            queued_sum: 35 * MS_NS,
            queued_max: 20 * MS_NS,
            buffering_added: 20 * MS_NS,
            dropped: 10 * MS_NS,
            restarts: 1,
        })
    );
    assert_eq!(
        source(&r, "Camera 3").audio,
        Some(AudioTotal {
            frames: 3,
            queued_sum: 7 * MS_NS,
            queued_max: 4 * MS_NS,
            buffering_added: 10 * MS_NS,
            dropped: 2 * MS_NS,
            restarts: 0,
        })
    );
    assert_eq!(source(&r, "Overlay").audio, None);
    let plugin_audio = Some(AudioTotal {
        queued_max: 20 * MS_NS,
        buffering_added: 30 * MS_NS,
        dropped: 12 * MS_NS,
        restarts: 1,
        ..AudioTotal::default()
    });
    assert_eq!(plugin(&r.plugins, "distroav").audio, plugin_audio);
    assert_eq!(plugin(&r.plugins, "browser").audio, None);
    let (_, totals) = p.plugin_totals();
    assert_eq!(plugin(&totals, "distroav").audio, plugin_audio);
}

#[test]
fn the_json_has_the_audio_queue_of_sources_with_audio_only() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    let json = results_json(&p.run_results());
    assert!(
        json.contains(concat!(
            r#""late_frames":0,"audio_queued_avg_ns":11666666,"audio_queued_max_ns":20000000,"#,
            r#""audio_buffering_added_ns":20000000,"audio_dropped_ns":10000000,"audio_restarts":1,"removed":false}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(concat!(
            r#""late_frames":0,"audio_queued_max_ns":20000000,"audio_buffering_added_ns":30000000,"#,
            r#""audio_dropped_ns":12000000,"audio_restarts":1}"#
        )),
        "{json}"
    );
    let overlay = json
        .split(r#"{"name":"Overlay""#)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the overlay row");
    assert!(!overlay.contains("audio"), "{overlay}");
}

#[test]
fn the_audio_totals_wrap_at_2_32() {
    let host = Sim::new();
    let p = run(&host);
    host.set(A, 0, u32::MAX, u32::MAX - 47, u32::MAX);
    frame(&p, &host, &[A]);
    host.set(A, 0, 0, 0, 0);
    frame(&p, &host, &[A]);
    host.set(A, 0, 1, 48, 1);
    frame(&p, &host, &[A]);
    host.set(A, 0, 1, 48, 1);
    frame(&p, &host, &[A]);
    let audio = source(&p.run_results(), "Camera 2").audio.expect("audio");
    // 2 ms of buffering, 96 frames (2 ms) dropped, 2 restarts.
    assert_eq!(
        (audio.buffering_added, audio.dropped, audio.restarts),
        (2 * MS_NS, 2 * MS_NS, 2)
    );
}

#[test]
fn a_removed_source_keeps_its_audio_queue() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    p.delete_source(A, &host);
    frame(&p, &host, &[B, C]);
    let r = p.run_results();
    let camera = source(&r, "Camera 2");
    assert!(camera.removed);
    assert_eq!(camera.audio.map(|a| a.restarts), Some(1));
    assert_eq!(source(&r, "Camera 3").audio.map(|a| a.frames), Some(4));
}

#[test]
fn the_totals_block_names_audio_buffering_drops_and_restarts() {
    let with = |buffering: u64, dropped: u64, restarts: u64| PluginTotal {
        plugin: "linux-alsa".to_owned(),
        render_sum: 0,
        render_max: 0,
        tick_sum: 4 * QUICK,
        late_frames: 0,
        audio: Some(AudioTotal {
            queued_max: 5 * MS_NS,
            buffering_added: buffering,
            dropped,
            restarts,
            ..AudioTotal::default()
        }),
        ..PluginTotal::default()
    };
    assert_eq!(
        totals_lines(4, &[with(30 * MS_NS, 12_345_678, 2)])[1],
        "  linux-alsa: render 0.00 ms per frame (max 0.00 ms), tick 0.10 ms per frame, 0 late frames, audio: 30.00 ms buffering added, 12.34 ms dropped, 2 restarts"
    );
    assert_eq!(
        totals_lines(4, &[with(0, 0, 1)])[1],
        "  linux-alsa: render 0.00 ms per frame (max 0.00 ms), tick 0.10 ms per frame, 0 late frames, audio: 0.00 ms buffering added, 0.00 ms dropped, 1 restart"
    );
    assert_eq!(
        totals_lines(4, &[with(0, 0, 0)])[1],
        "  linux-alsa: render 0.00 ms per frame (max 0.00 ms), tick 0.10 ms per frame, 0 late frames"
    );
}
