//! Tier 1: the time in encoders in a profiler run and the session totals
//! (#6046). At each collection the profiler reads the encoder list
//! (`obs_encoder_profiler_enum`): for each encoder its serial number, name,
//! plugin, video or audio, running totals of the ns its encode calls took
//! and of the calls, and the slowest call since the read before. A
//! collection counts the differences to the read before and the slowest
//! call. An encoder is known by its serial number, not its address.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    EncodeTotal, EncoderSample, EncoderTotal, Handle, Host, PluginTotal, RangeData, RunResults,
    SourceLabel, SourceProfiler, results_json, totals_lines,
};

const OVERLAY: Handle = 0x3000;

const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock, the source labels, and the encoder list.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
    encoders: RefCell<Vec<EncoderSample>>,
}

impl Sim {
    fn new() -> Self {
        Self {
            times: RefCell::new(VecDeque::new()),
            now: Cell::new(1_000 * MS),
            labels: BTreeMap::from([(
                OVERLAY,
                SourceLabel {
                    name: "Overlay".to_owned(),
                    plugin: Some("browser".to_owned()),
                },
            )]),
            encoders: RefCell::new(Vec::new()),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }

    /// Adds or updates the encoder with this serial number.
    fn set(&self, e: Enc, ns: u32, calls: u32, max_ns: u32) {
        let mut list = self.encoders.borrow_mut();
        let sample = EncoderSample {
            serial: e.serial,
            name: e.name.to_owned(),
            plugin: Some(e.plugin.to_owned()),
            video: e.video,
            ns,
            calls,
            max_ns,
        };
        match list.iter_mut().find(|s| s.serial == e.serial) {
            Some(s) => *s = sample,
            None => list.push(sample),
        }
    }

    /// The encoder is destroyed: it leaves the list.
    fn destroy(&self, e: Enc) {
        self.encoders.borrow_mut().retain(|s| s.serial != e.serial);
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
    fn encoders(&self, out: &mut Vec<EncoderSample>) {
        // As the libobs walk: each read puts the slowest call back to 0.
        let mut list = self.encoders.borrow_mut();
        out.clear();
        out.extend(list.iter().cloned());
        for e in list.iter_mut() {
            e.max_ns = 0;
        }
    }
    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels.get(&source).cloned().unwrap_or_default()
    }
}

#[derive(Clone, Copy)]
struct Enc {
    serial: u64,
    name: &'static str,
    plugin: &'static str,
    video: bool,
}

const X264: Enc = Enc {
    serial: 1,
    name: "Video",
    plugin: "obs-x264",
    video: true,
};
const AAC: Enc = Enc {
    serial: 2,
    name: "Audio",
    plugin: "obs-ffmpeg",
    video: false,
};

/// One frame: the overlay's tick (no render passes), then the collection.
fn frame(p: &SourceProfiler, host: &Sim) {
    p.frame_begin();
    if p.is_enabled() {
        host.after(0);
        host.after(QUICK);
    }
    let start = p.source_tick_start(host);
    p.source_tick_end(OVERLAY, start, host);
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

fn encoder<'a>(results: &'a RunResults, name: &str) -> &'a EncoderTotal {
    results
        .encoders
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name} is in the encoders"))
}

fn plugin<'a>(plugins: &'a [PluginTotal], name: &str) -> &'a PluginTotal {
    plugins
        .iter()
        .find(|p| p.plugin == name)
        .unwrap_or_else(|| panic!("{name} is in the totals"))
}

/// Four frames of a video and an audio encoder of two plugins, and a source
/// (browser) without encoders. The first read is the start: the x264
/// encoder's 1 ms in 10 calls before it does not count.
fn four_frames(p: &SourceProfiler, host: &Sim) {
    host.set(X264, 1_000_000, 10, 0);
    host.set(AAC, 0, 0, 0);
    frame(p, host);
    host.set(X264, 3_000_000, 20, 300_000);
    host.set(AAC, 500_000, 5, 150_000);
    frame(p, host);
    host.set(X264, 3_500_000, 30, 100_000);
    host.set(AAC, 1_500_000, 10, 400_000);
    frame(p, host);
    host.set(X264, 3_500_000, 30, 0);
    host.set(AAC, 1_500_000, 10, 0);
    frame(p, host);
}

#[test]
fn a_run_counts_the_time_in_each_encoder() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    let r = p.run_results();
    assert_eq!(r.frames, 3, "the overlay's frames are the time base");
    assert_eq!(
        r.encoders,
        vec![
            EncoderTotal {
                name: "Video".to_owned(),
                plugin: "obs-x264".to_owned(),
                video: true,
                encode: EncodeTotal {
                    ns: 2_500_000,
                    calls: 20,
                    max_ns: 300_000,
                },
                removed: false,
            },
            EncoderTotal {
                name: "Audio".to_owned(),
                plugin: "obs-ffmpeg".to_owned(),
                video: false,
                encode: EncodeTotal {
                    ns: 1_500_000,
                    calls: 10,
                    max_ns: 400_000,
                },
                removed: false,
            },
        ]
    );
    // A plugin with encoders and no sources gets a row.
    let x264 = plugin(&r.plugins, "obs-x264");
    assert_eq!(x264.render_sum, 0);
    assert_eq!(
        x264.encode,
        Some(EncodeTotal {
            ns: 2_500_000,
            calls: 20,
            max_ns: 300_000,
        })
    );
    assert_eq!(
        plugin(&r.plugins, "obs-ffmpeg").encode.map(|e| e.calls),
        Some(10)
    );
    assert_eq!(plugin(&r.plugins, "browser").encode, None);
    let (_, totals) = p.plugin_totals();
    assert_eq!(plugin(&totals, "obs-x264").encode, x264.encode);
}

#[test]
fn the_json_has_the_encoders_and_their_plugins() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    let json = results_json(&p.run_results());
    // Per profiled frame: 2.5 ms over 3 frames.
    assert!(
        json.ends_with(concat!(
            r#","encoders":[{"name":"Video","plugin":"obs-x264","type":"video","encode_ns":833333,"encode_max_ns":300000,"encode_calls":20,"removed":false},"#,
            r#"{"name":"Audio","plugin":"obs-ffmpeg","type":"audio","encode_ns":500000,"encode_max_ns":400000,"encode_calls":10,"removed":false}]}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(concat!(
            r#"{"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"#,
            r#""encode_ns":833333,"encode_max_ns":300000,"encode_calls":20}"#
        )),
        "{json}"
    );
    let browser = json
        .split(r#"{"plugin":"browser""#)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the browser row");
    assert!(!browser.contains("encode"), "{browser}");
}

#[test]
fn an_encoder_without_calls_has_no_row() {
    let host = Sim::new();
    let p = run(&host);
    for _ in 0..4 {
        host.set(X264, 7_000, 3, 0);
        frame(&p, &host);
    }
    let r = p.run_results();
    assert_eq!(r.encoders, Vec::new());
    assert!(r.plugins.iter().all(|t| t.plugin != "obs-x264"));
    assert!(!results_json(&r).contains("encoders"));
}

#[test]
fn a_new_encoder_is_known_by_its_serial_number() {
    // Outputs reset: the encoder is destroyed and one with the same name
    // (and, in libobs, often the same address) is created. Its counters
    // start again at 0: it is a new row, not a wrap of the old one.
    let host = Sim::new();
    let p = run(&host);
    host.set(X264, 4_000_000, 40, 0);
    frame(&p, &host);
    host.set(X264, 6_000_000, 50, 200_000);
    frame(&p, &host);
    host.destroy(X264);
    let again = Enc { serial: 7, ..X264 };
    host.set(again, 0, 0, 0);
    frame(&p, &host);
    host.set(again, 1_000_000, 2, 600_000);
    frame(&p, &host);
    let r = p.run_results();
    assert_eq!(
        r.encoders,
        vec![
            EncoderTotal {
                name: "Video".to_owned(),
                plugin: "obs-x264".to_owned(),
                video: true,
                encode: EncodeTotal {
                    ns: 2_000_000,
                    calls: 10,
                    max_ns: 200_000,
                },
                removed: true,
            },
            EncoderTotal {
                name: "Video".to_owned(),
                plugin: "obs-x264".to_owned(),
                video: true,
                encode: EncodeTotal {
                    ns: 1_000_000,
                    calls: 2,
                    max_ns: 600_000,
                },
                removed: false,
            },
        ]
    );
    assert_eq!(
        plugin(&r.plugins, "obs-x264").encode,
        Some(EncodeTotal {
            ns: 3_000_000,
            calls: 12,
            max_ns: 600_000,
        })
    );
}

#[test]
fn the_encoder_totals_wrap_at_2_32() {
    let host = Sim::new();
    let p = run(&host);
    host.set(X264, u32::MAX - 999, u32::MAX, 0);
    frame(&p, &host);
    host.set(X264, 1_000, 1, 5_000);
    frame(&p, &host);
    let r = p.run_results();
    assert_eq!(
        encoder(&r, "Video").encode,
        EncodeTotal {
            ns: 2_000,
            calls: 2,
            max_ns: 5_000,
        }
    );
}

#[test]
fn a_destroyed_encoder_keeps_its_time() {
    let host = Sim::new();
    let p = run(&host);
    four_frames(&p, &host);
    host.destroy(AAC);
    frame(&p, &host);
    let r = p.run_results();
    let aac = encoder(&r, "Audio");
    assert!(aac.removed);
    assert_eq!(aac.encode.calls, 10);
    assert!(!encoder(&r, "Video").removed);
}

#[test]
fn the_totals_block_names_the_encoder_time() {
    let with = |ns: u64, calls: u64| PluginTotal {
        plugin: "obs-x264".to_owned(),
        encode: Some(EncodeTotal {
            ns,
            calls,
            max_ns: 1_234_567,
        }),
        ..PluginTotal::default()
    };
    assert_eq!(
        totals_lines(4, &[with(10 * MS, 40)])[1],
        "  obs-x264: render 0.00 ms per frame (max 0.00 ms), tick 0.00 ms per frame, 0 late frames, encoders: 2.50 ms per frame (max 1.23 ms)"
    );
    // An encoder with no call this session adds nothing.
    assert_eq!(
        totals_lines(4, &[with(0, 0)])[1],
        "  obs-x264: render 0.00 ms per frame (max 0.00 ms), tick 0.00 ms per frame, 0 late frames"
    );
}
