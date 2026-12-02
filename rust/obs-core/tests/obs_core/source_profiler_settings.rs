//! Tier 1: the time in settings callbacks (#6085). libobs times each
//! `update` and `get_properties`/`get_properties2` call of a source, an
//! encoder or an output and gives it to the profiler with the object's
//! kind, name and plugin (`source_profiler_settings_call`). The calls are
//! rare and can be long (a properties callback that enumerates devices),
//! so the profiler keeps their ns in 64 bits and reports totals, not
//! averages per frame.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    EncodeTotal, Handle, Host, PluginTotal, RangeData, SettingsCall, SettingsObject, SettingsTotal,
    SourceLabel, SourceProfiler, results_json, totals_lines,
};

const OVERLAY: Handle = 0x3000;

const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock and the source labels.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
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
        }
    }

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
}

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

fn plugin<'a>(plugins: &'a [PluginTotal], name: &str) -> &'a PluginTotal {
    plugins
        .iter()
        .find(|p| p.plugin == name)
        .unwrap_or_else(|| panic!("{name} is in the totals"))
}

const fn total(ns: u64, calls: u64, max_ns: u64) -> EncodeTotal {
    EncodeTotal { ns, calls, max_ns }
}

/// A microphone source (obs-avip) with two updates and a properties call,
/// an encoder (obs-x264) with one update, and a recording output
/// (obs-ffmpeg) with one properties call, around two frames.
fn calls(p: &SourceProfiler, host: &Sim) {
    use SettingsCall::{Properties, Update};
    use SettingsObject::{Encoder, Output, Source};
    frame(p, host);
    p.settings_call(Update, Source, "Mic", Some("obs-avip"), 2 * MS);
    p.settings_call(Properties, Source, "Mic", Some("obs-avip"), 30 * MS);
    p.settings_call(Update, Encoder, "x264", Some("obs-x264"), MS);
    frame(p, host);
    p.settings_call(Update, Source, "Mic", Some("obs-avip"), 5 * MS);
    p.settings_call(Properties, Output, "Recording", Some("obs-ffmpeg"), 3 * MS);
    frame(p, host);
}

#[test]
fn a_run_counts_the_settings_calls_of_each_object() {
    let host = Sim::new();
    let p = run(&host);
    calls(&p, &host);
    let r = p.run_results();
    assert_eq!(
        r.settings,
        vec![
            SettingsTotal {
                name: "Mic".to_owned(),
                plugin: "obs-avip".to_owned(),
                object: SettingsObject::Source,
                update: total(7 * MS, 2, 5 * MS),
                properties: total(30 * MS, 1, 30 * MS),
            },
            SettingsTotal {
                name: "Recording".to_owned(),
                plugin: "obs-ffmpeg".to_owned(),
                object: SettingsObject::Output,
                update: EncodeTotal::default(),
                properties: total(3 * MS, 1, 3 * MS),
            },
            SettingsTotal {
                name: "x264".to_owned(),
                plugin: "obs-x264".to_owned(),
                object: SettingsObject::Encoder,
                update: total(MS, 1, MS),
                properties: EncodeTotal::default(),
            },
        ],
        "highest time first"
    );
    // A plugin with settings calls and no sources gets a row.
    let avip = plugin(&r.plugins, "obs-avip");
    assert_eq!(avip.update, Some(total(7 * MS, 2, 5 * MS)));
    assert_eq!(avip.properties, Some(total(30 * MS, 1, 30 * MS)));
    let x264 = plugin(&r.plugins, "obs-x264");
    assert_eq!(x264.update, Some(total(MS, 1, MS)));
    assert_eq!(x264.properties, None);
    assert_eq!(plugin(&r.plugins, "browser").update, None);
    let (_, session) = p.plugin_totals();
    assert_eq!(plugin(&session, "obs-avip").update, avip.update);
    assert_eq!(
        plugin(&session, "obs-ffmpeg").properties,
        Some(total(3 * MS, 1, 3 * MS))
    );
}

#[test]
fn objects_of_another_kind_or_plugin_get_their_own_row() {
    use SettingsCall::Update;
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    p.settings_call(Update, SettingsObject::Source, "NDI", Some("obs-avip"), MS);
    p.settings_call(
        Update,
        SettingsObject::Output,
        "NDI",
        Some("obs-avip"),
        2 * MS,
    );
    p.settings_call(Update, SettingsObject::Source, "NDI", None, 3 * MS);
    frame(&p, &host);
    let r = p.run_results();
    let rows: Vec<(&str, SettingsObject, u64)> = r
        .settings
        .iter()
        .map(|s| (s.plugin.as_str(), s.object, s.update.ns))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("core", SettingsObject::Source, 3 * MS),
            ("obs-avip", SettingsObject::Output, 2 * MS),
            ("obs-avip", SettingsObject::Source, MS),
        ]
    );
}

#[test]
fn a_call_longer_than_2_32_ns_keeps_its_time() {
    // A properties callback that waits five seconds for a device list.
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    let long = 5_000 * MS;
    p.settings_call(
        SettingsCall::Properties,
        SettingsObject::Source,
        "Camera",
        Some("linux-v4l2"),
        long,
    );
    p.settings_call(
        SettingsCall::Properties,
        SettingsObject::Source,
        "Camera",
        Some("linux-v4l2"),
        long,
    );
    let r = p.run_results();
    assert_eq!(r.settings[0].properties, total(2 * long, 2, long));
}

#[test]
fn no_call_is_counted_while_the_profiler_is_off() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    p.settings_call(
        SettingsCall::Update,
        SettingsObject::Source,
        "Mic",
        Some("obs-avip"),
        MS,
    );
    let (_, session) = p.plugin_totals();
    assert!(session.iter().all(|t| t.update.is_none()), "{session:?}");
    assert_eq!(p.run_results().settings, Vec::new());
}

#[test]
fn a_call_after_the_run_goes_to_the_session_only() {
    let host = Sim::new();
    let p = run(&host);
    p.enable(true);
    frame(&p, &host);
    p.run_stop(&host);
    p.settings_call(
        SettingsCall::Update,
        SettingsObject::Source,
        "Mic",
        Some("obs-avip"),
        MS,
    );
    assert_eq!(p.run_results().settings, Vec::new());
    let (_, session) = p.plugin_totals();
    assert_eq!(plugin(&session, "obs-avip").update, Some(total(MS, 1, MS)));
}

#[test]
fn the_json_has_the_settings_and_their_plugins() {
    let host = Sim::new();
    let p = run(&host);
    calls(&p, &host);
    let json = results_json(&p.run_results());
    // Totals in ns, not per frame.
    assert!(
        json.ends_with(concat!(
            r#","settings":[{"name":"Mic","plugin":"obs-avip","type":"source","update_ns":7000000,"update_max_ns":5000000,"update_calls":2,"properties_ns":30000000,"properties_max_ns":30000000,"properties_calls":1},"#,
            r#"{"name":"Recording","plugin":"obs-ffmpeg","type":"output","update_ns":0,"update_max_ns":0,"update_calls":0,"properties_ns":3000000,"properties_max_ns":3000000,"properties_calls":1},"#,
            r#"{"name":"x264","plugin":"obs-x264","type":"encoder","update_ns":1000000,"update_max_ns":1000000,"update_calls":1,"properties_ns":0,"properties_max_ns":0,"properties_calls":0}]}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(concat!(
            r#"{"plugin":"obs-avip","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"#,
            r#""update_ns":7000000,"update_max_ns":5000000,"update_calls":2,"properties_ns":30000000,"properties_max_ns":30000000,"properties_calls":1}"#
        )),
        "{json}"
    );
    assert!(
        json.contains(concat!(
            r#"{"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"#,
            r#""update_ns":1000000,"update_max_ns":1000000,"update_calls":1}"#
        )),
        "{json}"
    );
    let browser = json
        .split(r#"{"plugin":"browser""#)
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the browser row");
    assert!(!browser.contains("update_"), "{browser}");
}

#[test]
fn a_run_without_settings_calls_has_no_list() {
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    frame(&p, &host);
    assert!(!results_json(&p.run_results()).contains("settings"));
}

#[test]
fn the_totals_block_names_the_settings_time() {
    let with = |update: Option<EncodeTotal>, properties: Option<EncodeTotal>| PluginTotal {
        plugin: "obs-avip".to_owned(),
        update,
        properties,
        ..PluginTotal::default()
    };
    let base =
        "  obs-avip: render 0.00 ms per frame (max 0.00 ms), tick 0.00 ms per frame, 0 late frames";
    assert_eq!(
        totals_lines(
            4,
            &[with(
                Some(total(7 * MS, 2, 5_678_901)),
                Some(total(30 * MS, 1, 30 * MS))
            )]
        )[1],
        format!("{base}, settings: update 2 calls, max 5.67 ms; properties 1 call, max 30.00 ms")
    );
    assert_eq!(
        totals_lines(4, &[with(None, Some(total(3 * MS, 3, 1_500_000)))])[1],
        format!("{base}, settings: properties 3 calls, max 1.50 ms")
    );
    assert_eq!(
        totals_lines(4, &[with(Some(total(MS, 1, MS)), None)])[1],
        format!("{base}, settings: update 1 call, max 1.00 ms")
    );
    assert_eq!(totals_lines(4, &[with(None, None)])[1], base);
}
