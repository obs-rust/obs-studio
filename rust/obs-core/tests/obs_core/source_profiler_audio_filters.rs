//! Tier 1: the time in audio filters in a profiler run and the session
//! totals (#6015). After each tick the profiler reads the counters of a
//! filter with `filter_audio` (`obs_source_profiler_audio_filter_counters`):
//! running totals of the ns its `filter_audio` calls took and of the calls,
//! and the slowest call since the read before. A collection counts the
//! differences to the frame before and the slowest call.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    AudioFilterCounters, AudioFilterTotal, Handle, Host, PluginTotal, RangeData, RunResults,
    SourceLabel, SourceProfiler, SourceTotal, results_json, totals_lines,
};

const NOISE: Handle = 0x2000;
const OVERLAY: Handle = 0x3000;
const COMPRESSOR: Handle = 0x4000;

const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock, the labels, and each filter's counters.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    filters: RefCell<BTreeMap<Handle, AudioFilterCounters>>,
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
                (NOISE, label("Noise Suppression", Some("obs-filters"))),
                (OVERLAY, label("Overlay", Some("browser"))),
                (COMPRESSOR, label("Compressor", Some("obs-filters"))),
            ]),
            filters: RefCell::new(BTreeMap::new()),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    fn set(&self, filter: Handle, ns: u32, calls: u32, max_ns: u32) {
        self.filters
            .borrow_mut()
            .insert(filter, AudioFilterCounters { ns, calls, max_ns });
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
    fn audio_filter_counters(&self, source: Handle) -> Option<AudioFilterCounters> {
        self.filters.borrow().get(&source).copied()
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

/// Four frames of two audio filters (obs-filters) and a source without
/// one (browser). The noise filter's 1 ms in 10 calls before the run does
/// not count.
fn four_frames(p: &SourceProfiler, host: &Sim) {
    let all = [NOISE, OVERLAY, COMPRESSOR];
    host.set(NOISE, 1_000_000, 10, 0);
    host.set(COMPRESSOR, 0, 0, 0);
    frame(p, host, &all);
    host.set(NOISE, 3_000_000, 20, 300_000);
    host.set(COMPRESSOR, 500_000, 5, 150_000);
    frame(p, host, &all);
    host.set(NOISE, 3_500_000, 30, 100_000);
    host.set(COMPRESSOR, 1_500_000, 10, 400_000);
    frame(p, host, &all);
    host.set(NOISE, 3_500_000, 30, 0);
    host.set(COMPRESSOR, 1_500_000, 10, 0);
    frame(p, host, &all);
}

#[test]
fn a_run_counts_the_time_in_each_audio_filter() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    // Frames 1 to 3 are collected, each one frame later.
    let r = p.run_results();
    assert_eq!(r.frames, 3);
    assert_eq!(
        source(&r, "Noise Suppression").audio_filter,
        Some(AudioFilterTotal {
            ns: 2_500_000,
            calls: 20,
            max_ns: 300_000,
        })
    );
    assert_eq!(
        source(&r, "Compressor").audio_filter,
        Some(AudioFilterTotal {
            ns: 1_500_000,
            calls: 10,
            max_ns: 400_000,
        })
    );
    assert_eq!(source(&r, "Overlay").audio_filter, None);
    let plugin_filters = Some(AudioFilterTotal {
        ns: 4_000_000,
        calls: 30,
        max_ns: 400_000,
    });
    assert_eq!(
        plugin(&r.plugins, "obs-filters").audio_filter,
        plugin_filters
    );
    assert_eq!(plugin(&r.plugins, "browser").audio_filter, None);
    let (_, totals) = p.plugin_totals();
    assert_eq!(plugin(&totals, "obs-filters").audio_filter, plugin_filters);
}

#[test]
fn the_json_has_the_audio_filter_time_of_filters_only() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    let json = results_json(&p.run_results());
    // Per profiled frame: 2.5 ms over 3 frames.
    assert!(
        json.contains(concat!(
            r#""late_frames":0,"audio_filter_ns":833333,"audio_filter_max_ns":300000,"#,
            r#""audio_filter_calls":20,"removed":false}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(concat!(
            r#""late_frames":0,"audio_filter_ns":1333333,"audio_filter_max_ns":400000,"#,
            r#""audio_filter_calls":30}"#
        )),
        "{json}"
    );
    let overlay = json
        .split(r#"{"name":"Overlay""#)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the overlay row");
    assert!(!overlay.contains("audio_filter"), "{overlay}");
}

#[test]
fn the_audio_filter_totals_wrap_at_2_32() {
    let host = Sim::new();
    let p = run(&host);
    host.set(NOISE, u32::MAX - 999, u32::MAX, 0);
    frame(&p, &host, &[NOISE]);
    host.set(NOISE, 1_000, 1, 5_000);
    frame(&p, &host, &[NOISE]);
    host.set(NOISE, 1_000, 1, 0);
    frame(&p, &host, &[NOISE]);
    let filter = source(&p.run_results(), "Noise Suppression")
        .audio_filter
        .expect("audio filter time");
    assert_eq!(
        filter,
        AudioFilterTotal {
            ns: 2_000,
            calls: 2,
            max_ns: 5_000,
        }
    );
}

#[test]
fn a_removed_filter_keeps_its_audio_filter_time() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    p.delete_source(NOISE, &host);
    frame(&p, &host, &[OVERLAY, COMPRESSOR]);
    let r = p.run_results();
    let noise = source(&r, "Noise Suppression");
    assert!(noise.removed);
    assert_eq!(noise.audio_filter.map(|f| f.calls), Some(20));
    assert_eq!(
        source(&r, "Compressor").audio_filter.map(|f| f.calls),
        Some(10)
    );
}

#[test]
fn the_totals_block_names_the_audio_filter_time() {
    let with = |ns: u64, calls: u64| PluginTotal {
        plugin: "obs-filters".to_owned(),
        render_sum: 0,
        render_max: 0,
        tick_sum: 4 * QUICK,
        late_frames: 0,
        audio_filter: Some(AudioFilterTotal {
            ns,
            calls,
            max_ns: 1_234_567,
        }),
        ..PluginTotal::default()
    };
    assert_eq!(
        totals_lines(4, &[with(10 * MS, 40)])[1],
        "  obs-filters: render 0.00 ms per frame (max 0.00 ms), tick 0.10 ms per frame, 0 late frames, audio filters: 2.50 ms per frame (max 1.23 ms)"
    );
    // A filter with no call this session adds nothing.
    assert_eq!(
        totals_lines(4, &[with(0, 0)])[1],
        "  obs-filters: render 0.00 ms per frame (max 0.00 ms), tick 0.10 ms per frame, 0 late frames"
    );
}
