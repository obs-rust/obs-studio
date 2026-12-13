//! Tier 1: `obs_load_source()` and `obs_load_private_source()` (#6581) over
//! a recording model of saved data and the sources it creates. The model
//! holds each saved data's keys, applies `obs_data`'s default rule (a key
//! not saved reads its last default), hands out numbered sources and
//! canvases, and records every read and call in order, so the tests pin the
//! original's read order, the canvas branch of a scene or group, the
//! versioned-id fallback, the owned info id, each default set before its
//! read and each value rule, the monitoring migration and the Monitor Only
//! mute, the private settings replacement and the filter loop (each filter
//! loaded private, added, released, then its item). The unchanged C tests
//! that load sources (`test_load_sources`, `test_deinterlace_mode_load`,
//! `test_source_monitor_only_load`, ...) run on both libraries in Tier 2.
use core::ffi::CStr;
use std::collections::BTreeMap;

use obs_core::load_source::{Host, load_source};
use obs_core::source_load::semantic_version;

#[derive(Clone, Debug, PartialEq)]
enum Val {
    Int(i64),
    Double(f64),
    Bool(bool),
    Str(&'static str),
    Obj(u32),
    Array(Vec<u32>),
}

#[derive(Clone, Default)]
struct Saved {
    keys: BTreeMap<&'static str, Val>,
    defaults: BTreeMap<&'static str, Val>,
}

#[derive(Clone, Default)]
struct Created {
    owns_info_id: bool,
    unversioned_id: Option<&'static str>,
    default_flags: u32,
    caps: u32,
    private_settings: u32,
}

struct Model {
    data: BTreeMap<u32, Saved>,
    sources: Vec<Created>,
    /// The next source's answers.
    next_source: Created,
    log: Vec<String>,
    main_canvas: Option<u32>,
    next_id: u32,
}

const OLD_PRIVATE: u32 = 900;

impl Model {
    fn new() -> Self {
        Self {
            data: BTreeMap::new(),
            sources: Vec::new(),
            next_source: Created {
                private_settings: OLD_PRIVATE,
                default_flags: 0,
                ..Created::default()
            },
            log: Vec::new(),
            main_canvas: Some(1),
            next_id: 500,
        }
    }
    fn saved(&mut self, id: u32, keys: &[(&'static str, Val)]) {
        self.data.insert(
            id,
            Saved {
                keys: keys.iter().cloned().collect(),
                defaults: BTreeMap::new(),
            },
        );
    }
    fn ev(&mut self, text: String) {
        self.log.push(text);
    }
    fn key(name: &CStr) -> &'static str {
        Box::leak(name.to_str().unwrap().to_owned().into_boxed_str())
    }
    fn read(&self, data: u32, name: &'static str) -> Option<Val> {
        let saved = self.data.get(&data)?;
        saved
            .keys
            .get(name)
            .or_else(|| saved.defaults.get(name))
            .cloned()
    }
    fn has(&self, needle: &str) -> bool {
        self.log.iter().any(|e| e == needle)
    }
    fn pos(&self, needle: &str) -> usize {
        self.log
            .iter()
            .position(|e| e == needle)
            .unwrap_or_else(|| panic!("{needle} not in {:#?}", self.log))
    }
}

type Str = Option<&'static str>;

fn s(text: Str) -> &'static str {
    text.unwrap_or("(null)")
}

impl Host for Model {
    type Source = usize;
    type Data = u32;
    type Array = u32;
    type Canvas = u32;
    type Str = Str;

    fn get_array(&mut self, data: u32, name: &'static CStr) -> Option<u32> {
        let key = Self::key(name);
        self.ev(format!("get_array {data} {key}"));
        match self.read(data, key) {
            Some(Val::Array(_)) => Some(data + 10_000),
            _ => None,
        }
    }
    fn get_string(&mut self, data: u32, name: &'static CStr) -> Str {
        let key = Self::key(name);
        self.ev(format!("get_string {data} {key}"));
        match self.read(data, key) {
            Some(Val::Str(text)) => Some(text),
            _ => Some(""),
        }
    }
    fn get_obj(&mut self, data: u32, name: &'static CStr) -> u32 {
        let key = Self::key(name);
        self.ev(format!("get_obj {data} {key}"));
        match self.read(data, key) {
            Some(Val::Obj(obj)) => obj,
            _ => 0,
        }
    }
    fn get_int(&mut self, data: u32, name: &'static CStr) -> i64 {
        let key = Self::key(name);
        self.ev(format!("get_int {data} {key}"));
        match self.read(data, key) {
            Some(Val::Int(v)) => v,
            _ => 0,
        }
    }
    fn get_double(&mut self, data: u32, name: &'static CStr) -> f64 {
        let key = Self::key(name);
        self.ev(format!("get_double {data} {key}"));
        match self.read(data, key) {
            Some(Val::Double(v)) => v,
            _ => 0.0,
        }
    }
    fn get_bool(&mut self, data: u32, name: &'static CStr) -> bool {
        let key = Self::key(name);
        self.ev(format!("get_bool {data} {key}"));
        matches!(self.read(data, key), Some(Val::Bool(true)))
    }
    fn set_default_double(&mut self, data: u32, name: &'static CStr, value: f64) {
        let key = Self::key(name);
        self.ev(format!("default {data} {key}={value}"));
        let saved = self.data.entry(data).or_default();
        saved.defaults.insert(key, Val::Double(value));
    }
    fn set_default_int(&mut self, data: u32, name: &'static CStr, value: i64) {
        let key = Self::key(name);
        self.ev(format!("default {data} {key}={value}"));
        let saved = self.data.entry(data).or_default();
        saved.defaults.insert(key, Val::Int(value));
    }
    fn set_default_bool(&mut self, data: u32, name: &'static CStr, value: bool) {
        let key = Self::key(name);
        self.ev(format!("default {data} {key}={value}"));
        let saved = self.data.entry(data).or_default();
        saved.defaults.insert(key, Val::Bool(value));
    }
    fn set_bool(&mut self, data: u32, name: &'static CStr, value: bool) {
        let key = Self::key(name);
        self.ev(format!("set {data} {key}={value}"));
        let saved = self.data.entry(data).or_default();
        saved.keys.insert(key, Val::Bool(value));
    }
    fn is_empty(&mut self, text: Str) -> bool {
        text.unwrap().is_empty()
    }
    fn type_is_scene(&mut self, id: Str) -> bool {
        self.ev(format!("is_scene {}", s(id)));
        id == Some("scene")
    }
    fn type_is_group(&mut self, id: Str) -> bool {
        self.ev(format!("is_group {}", s(id)));
        id == Some("group")
    }
    fn canvas_by_uuid(&mut self, uuid: Str) -> Option<u32> {
        self.ev(format!("canvas_by_uuid {}", s(uuid)));
        (uuid == Some("canvas-found")).then_some(7)
    }
    fn main_canvas_ref(&mut self) -> Option<u32> {
        self.ev("main_canvas_ref".to_owned());
        self.main_canvas
    }
    fn create(
        &mut self,
        canvas: Option<u32>,
        id: Str,
        name: Str,
        uuid: Str,
        settings: u32,
        hotkeys: u32,
        prev_ver: u32,
        is_private: bool,
    ) -> usize {
        let index = self.sources.len();
        self.ev(format!(
            "create {index} canvas={canvas:?} id={} name={} uuid={} settings={settings} \
             hotkeys={hotkeys} prev_ver={prev_ver:#x} private={is_private}",
            s(id),
            s(name),
            s(uuid)
        ));
        let next = self.next_source.clone();
        self.sources.push(next);
        index
    }
    fn owns_info_id(&mut self, source: usize) -> bool {
        self.ev(format!("owns_info_id {source}"));
        self.sources[source].owns_info_id
    }
    fn set_unversioned_id(&mut self, source: usize, id: Str) {
        self.ev(format!("set_unversioned_id {source} {}", s(id)));
        self.sources[source].unversioned_id = id;
    }
    fn canvas_release(&mut self, canvas: Option<u32>) {
        self.ev(format!("canvas_release {canvas:?}"));
    }
    fn data_release(&mut self, data: u32) {
        self.ev(format!("data_release {data}"));
    }
    fn output_flags(&mut self, source: usize) -> u32 {
        self.ev(format!("output_flags {source}"));
        self.sources[source].caps
    }
    fn set_volume(&mut self, source: usize, volume: f32) {
        self.ev(format!("volume {source} {volume:?}"));
    }
    fn set_balance(&mut self, source: usize, balance: f32) {
        self.ev(format!("balance {source} {balance:?}"));
    }
    fn set_sync_offset(&mut self, source: usize, offset: i64) {
        self.ev(format!("sync {source} {offset}"));
    }
    fn set_audio_mixers(&mut self, source: usize, mixers: u32) {
        self.ev(format!("mixers {source} {mixers:#x}"));
    }
    fn default_flags(&mut self, source: usize) -> u32 {
        self.ev(format!("default_flags {source}"));
        self.sources[source].default_flags
    }
    fn set_flags(&mut self, source: usize, flags: u32) {
        self.ev(format!("flags {source} {flags:#x}"));
    }
    fn set_enabled(&mut self, source: usize, enabled: bool) {
        self.ev(format!("enabled {source} {enabled}"));
    }
    fn set_muted(&mut self, source: usize, muted: bool) {
        self.ev(format!("muted {source} {muted}"));
    }
    fn enable_push_to_mute(&mut self, source: usize, enabled: bool) {
        self.ev(format!("ptm {source} {enabled}"));
    }
    fn set_push_to_mute_delay(&mut self, source: usize, delay: u64) {
        self.ev(format!("ptm_delay {source} {delay}"));
    }
    fn enable_push_to_talk(&mut self, source: usize, enabled: bool) {
        self.ev(format!("ptt {source} {enabled}"));
    }
    fn set_push_to_talk_delay(&mut self, source: usize, delay: u64) {
        self.ev(format!("ptt_delay {source} {delay}"));
    }
    fn set_deinterlace_mode(&mut self, source: usize, mode: i32) {
        self.ev(format!("di_mode {source} {mode}"));
    }
    fn set_deinterlace_field_order(&mut self, source: usize, order: i32) {
        self.ev(format!("di_order {source} {order}"));
    }
    fn set_monitoring_enabled(&mut self, source: usize, enabled: bool) {
        self.ev(format!("monitoring {source} {enabled}"));
    }
    fn private_settings(&mut self, source: usize) -> u32 {
        self.ev(format!("private_settings {source}"));
        self.sources[source].private_settings
    }
    fn set_private_settings(&mut self, source: usize, data: u32) {
        self.ev(format!("set_private_settings {source} {data}"));
        self.sources[source].private_settings = data;
    }
    fn is_null(&mut self, data: u32) -> bool {
        data == 0
    }
    fn data_create(&mut self) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        self.ev(format!("data_create {id}"));
        id
    }
    fn array_count(&mut self, array: u32) -> usize {
        self.ev(format!("array_count {array}"));
        match self.read(array - 10_000, "filters") {
            Some(Val::Array(items)) => items.len(),
            _ => 0,
        }
    }
    fn array_item(&mut self, array: u32, index: usize) -> u32 {
        self.ev(format!("array_item {array} {index}"));
        match self.read(array - 10_000, "filters") {
            Some(Val::Array(items)) => items[index],
            _ => 0,
        }
    }
    fn filter_add(&mut self, source: usize, filter: usize) {
        self.ev(format!("filter_add {source} {filter}"));
    }
    fn release(&mut self, source: usize) {
        self.ev(format!("release {source}"));
    }
    fn array_release(&mut self, array: u32) {
        self.ev(format!("array_release {array}"));
    }
}

/// A saved input with every key the save writes.
fn full_input() -> Vec<(&'static str, Val)> {
    vec![
        ("name", Val::Str("Mic")),
        ("uuid", Val::Str("uuid-1")),
        ("id", Val::Str("input")),
        ("versioned_id", Val::Str("input_v2")),
        ("settings", Val::Obj(11)),
        ("hotkeys", Val::Obj(12)),
        ("prev_ver", Val::Int(i64::from(semantic_version(32, 0, 0)))),
        ("volume", Val::Double(0.5)),
        ("balance", Val::Double(0.25)),
        ("sync", Val::Int(-40)),
        ("mixers", Val::Int(5)),
        ("flags", Val::Int(2)),
        ("enabled", Val::Bool(false)),
        ("muted", Val::Bool(true)),
        ("push-to-mute", Val::Bool(true)),
        ("push-to-mute-delay", Val::Int(300)),
        ("push-to-talk", Val::Bool(true)),
        ("push-to-talk-delay", Val::Int(400)),
        ("deinterlace_mode", Val::Int(4)),
        ("deinterlace_field_order", Val::Int(1)),
        ("monitoring_type", Val::Int(0)),
        ("monitoring_enabled", Val::Bool(true)),
        ("private_settings", Val::Obj(13)),
    ]
}

fn run(model: &mut Model, data: u32, is_private: bool) -> usize {
    load_source(model, data, is_private)
}

#[test]
fn full_input_reads_and_calls_in_the_original_order() {
    let mut m = Model::new();
    m.saved(1, &full_input());
    let source = run(&mut m, 1, false);
    assert_eq!(source, 0);
    let prev = semantic_version(32, 0, 0);
    let expected: Vec<String> = [
        "get_array 1 filters",
        "get_string 1 name",
        "get_string 1 uuid",
        "get_string 1 id",
        "get_string 1 versioned_id",
        "get_obj 1 settings",
        "get_obj 1 hotkeys",
        "get_int 1 prev_ver",
        "is_scene input",
        "is_group input",
        &format!(
            "create 0 canvas=None id=input_v2 name=Mic uuid=uuid-1 settings=11 hotkeys=12 \
             prev_ver={prev:#x} private=false"
        ),
        "owns_info_id 0",
        "canvas_release None",
        "data_release 12",
        "output_flags 0",
        "default 1 volume=1",
        "get_double 1 volume",
        "volume 0 0.5",
        "default 1 balance=0.5",
        "get_double 1 balance",
        "balance 0 0.25",
        "get_int 1 sync",
        "sync 0 -40",
        "default 1 mixers=63",
        "get_int 1 mixers",
        "mixers 0 0x5",
        "default_flags 0",
        "default 1 flags=0",
        "get_int 1 flags",
        "flags 0 0x2",
        "default 1 enabled=true",
        "get_bool 1 enabled",
        "enabled 0 false",
        "default 1 muted=false",
        "get_bool 1 muted",
        "muted 0 true",
        "default 1 push-to-mute=false",
        "get_bool 1 push-to-mute",
        "ptm 0 true",
        "default 1 push-to-mute-delay=0",
        "get_int 1 push-to-mute-delay",
        "ptm_delay 0 300",
        "default 1 push-to-talk=false",
        "get_bool 1 push-to-talk",
        "ptt 0 true",
        "default 1 push-to-talk-delay=0",
        "get_int 1 push-to-talk-delay",
        "ptt_delay 0 400",
        "get_int 1 deinterlace_mode",
        "di_mode 0 4",
        "get_int 1 deinterlace_field_order",
        "di_order 0 1",
        "get_int 1 monitoring_type",
        "default 1 monitoring_enabled=false",
        // Saved before 33.0: the migrated type (none) is stored over the
        // saved monitoring_enabled.
        "set 1 monitoring_enabled=false",
        "get_bool 1 monitoring_enabled",
        "monitoring 0 false",
        "private_settings 0",
        &format!("data_release {OLD_PRIVATE}"),
        "get_obj 1 private_settings",
        "set_private_settings 0 13",
        "data_release 11",
    ]
    .iter()
    .map(|e| (*e).to_owned())
    .collect();
    assert_eq!(m.log, expected);
}

#[test]
fn private_load_creates_a_private_source() {
    let mut m = Model::new();
    m.saved(1, &full_input());
    run(&mut m, 1, true);
    assert!(m.log[10].ends_with("private=true"), "{}", m.log[10]);
}

#[test]
fn empty_versioned_id_falls_back_to_the_id() {
    let mut m = Model::new();
    let mut keys = full_input();
    keys.retain(|(k, _)| *k != "versioned_id");
    m.saved(1, &keys);
    run(&mut m, 1, false);
    assert!(m.log[10].contains(" id=input "), "{}", m.log[10]);
}

#[test]
fn owned_info_id_takes_the_saved_unversioned_id() {
    let mut m = Model::new();
    m.next_source.owns_info_id = true;
    m.saved(1, &full_input());
    run(&mut m, 1, false);
    let at = m.pos("owns_info_id 0");
    assert_eq!(m.log[at + 1], "set_unversioned_id 0 input");
    assert_eq!(m.log[at + 2], "canvas_release None");
    assert_eq!(m.sources[0].unversioned_id, Some("input"));
}

fn scene(id: &'static str, canvas_uuid: Option<&'static str>) -> Vec<(&'static str, Val)> {
    let mut keys = full_input();
    keys.retain(|(k, _)| *k != "id" && *k != "versioned_id");
    keys.push(("id", Val::Str(id)));
    if let Some(uuid) = canvas_uuid {
        keys.push(("canvas_uuid", Val::Str(uuid)));
    }
    keys
}

#[test]
fn scene_finds_its_canvas_by_uuid() {
    let mut m = Model::new();
    m.saved(1, &scene("scene", Some("canvas-found")));
    run(&mut m, 1, false);
    // Short circuit: a scene is never asked whether it is a group.
    assert!(!m.has("is_group scene"));
    let at = m.pos("is_scene scene");
    assert_eq!(m.log[at + 1], "get_string 1 canvas_uuid");
    assert_eq!(m.log[at + 2], "canvas_by_uuid canvas-found");
    assert!(m.log[at + 3].starts_with("create 0 canvas=Some(7) id=scene "));
    assert!(!m.has("main_canvas_ref"));
    assert!(m.has("canvas_release Some(7)"));
}

#[test]
fn group_without_a_known_canvas_takes_the_main_canvas() {
    let mut m = Model::new();
    m.saved(1, &scene("group", Some("gone")));
    run(&mut m, 1, false);
    let at = m.pos("is_group group");
    assert_eq!(m.log[at + 1], "get_string 1 canvas_uuid");
    assert_eq!(m.log[at + 2], "canvas_by_uuid gone");
    assert_eq!(m.log[at + 3], "main_canvas_ref");
    assert!(m.log[at + 4].starts_with("create 0 canvas=Some(1) id=group "));
    assert!(m.has("canvas_release Some(1)"));
}

#[test]
fn scene_with_no_main_canvas_creates_without_one() {
    let mut m = Model::new();
    m.main_canvas = None;
    m.saved(1, &scene("scene", None));
    run(&mut m, 1, false);
    assert!(m.has("canvas_by_uuid "));
    assert!(m.log.iter().any(|e| e.starts_with("create 0 canvas=None ")));
    assert!(m.has("canvas_release None"));
}

#[test]
fn missing_keys_read_their_defaults() {
    let mut m = Model::new();
    m.next_source.default_flags = 0x24;
    m.saved(1, &[("id", Val::Str("input"))]);
    run(&mut m, 1, false);
    for event in [
        "volume 0 1.0",
        "balance 0 0.5",
        "sync 0 0",
        "mixers 0 0x3f",
        "default 1 flags=36",
        "flags 0 0x24",
        "enabled 0 true",
        "muted 0 false",
        "ptm 0 false",
        "ptm_delay 0 0",
        "ptt 0 false",
        "ptt_delay 0 0",
        "di_mode 0 0",
        "di_order 0 0",
        "monitoring 0 false",
    ] {
        assert!(m.has(event), "{event} not in {:#?}", m.log);
    }
    // prev_ver 0 is before 33.0: monitoring_enabled is stored, off.
    assert!(m.has("set 1 monitoring_enabled=false"));
}

#[test]
fn value_rules_apply_at_their_edges() {
    let mut m = Model::new();
    let mut keys = full_input();
    keys.retain(|(k, _)| {
        !matches!(
            *k,
            "volume"
                | "balance"
                | "mixers"
                | "flags"
                | "push-to-mute-delay"
                | "push-to-talk-delay"
                | "deinterlace_mode"
                | "deinterlace_field_order"
                | "prev_ver"
        )
    });
    keys.extend([
        ("volume", Val::Double(-3.0)),
        ("balance", Val::Double(7.0)),
        ("mixers", Val::Int(0x1_0000_0007)),
        ("flags", Val::Int(-1)),
        ("push-to-mute-delay", Val::Int(-5)),
        ("push-to-talk-delay", Val::Int(i64::MAX)),
        ("deinterlace_mode", Val::Int(1 << 40)),
        ("deinterlace_field_order", Val::Int(0x1_0000_0002)),
        ("prev_ver", Val::Int(0x7_2100_0000)),
    ]);
    m.saved(1, &keys);
    run(&mut m, 1, false);
    for event in [
        "volume 0 0.0",
        "balance 0 1.0",
        "mixers 0 0x7",
        "flags 0 0xffffffff",
        "ptm_delay 0 0",
        &format!("ptt_delay 0 {}", i64::MAX),
        "di_mode 0 0",
        "di_order 0 2",
    ] {
        assert!(m.has(event), "{event} not in {:#?}", m.log);
    }
    assert!(m.log[10].contains("prev_ver=0x21000000 "), "{}", m.log[10]);
}

#[test]
fn old_monitor_by_default_source_is_migrated() {
    let mut m = Model::new();
    m.next_source.caps = obs_core::source_load::MONITOR_BY_DEFAULT;
    let mut keys = full_input();
    keys.retain(|(k, _)| *k != "prev_ver");
    keys.push(("prev_ver", Val::Int(i64::from(semantic_version(23, 0, 0)))));
    m.saved(1, &keys);
    run(&mut m, 1, false);
    let at = m.pos("get_int 1 monitoring_type");
    assert_eq!(
        m.log[at + 1..at + 6],
        [
            "mixers 0 0x3f",
            "default 1 monitoring_enabled=false",
            "set 1 monitoring_enabled=true",
            "get_bool 1 monitoring_enabled",
            "monitoring 0 true",
        ]
    );
    // Monitor Only before 33.0: muted after monitoring.
    assert_eq!(m.log[at + 6], "muted 0 true");
}

#[test]
fn monitor_only_before_33_is_muted_and_after_is_not() {
    for (version, mutes) in [((32, 9, 0), true), ((33, 0, 0), false)] {
        let mut m = Model::new();
        let mut keys = full_input();
        keys.retain(|(k, _)| *k != "prev_ver" && *k != "monitoring_type" && *k != "muted");
        keys.push((
            "prev_ver",
            Val::Int(i64::from(semantic_version(version.0, version.1, version.2))),
        ));
        keys.push(("monitoring_type", Val::Int(1)));
        m.saved(1, &keys);
        run(&mut m, 1, false);
        let at = m.pos("monitoring 0 true");
        assert_eq!(m.log[at + 1] == "muted 0 true", mutes, "{version:?}");
        assert_eq!(
            m.has("set 1 monitoring_enabled=true"),
            mutes,
            "{version:?} stores monitoring_enabled only before 33.0"
        );
    }
}

#[test]
fn no_saved_private_settings_makes_new_data() {
    let mut m = Model::new();
    let mut keys = full_input();
    keys.retain(|(k, _)| *k != "private_settings");
    m.saved(1, &keys);
    run(&mut m, 1, false);
    let at = m.pos("get_obj 1 private_settings");
    assert_eq!(
        m.log[at + 1..at + 4],
        [
            "set_private_settings 0 0",
            "data_create 501",
            "set_private_settings 0 501",
        ]
    );
    assert_eq!(m.sources[0].private_settings, 501);
}

#[test]
fn filters_load_private_in_order_and_are_released() {
    let mut m = Model::new();
    let mut keys = full_input();
    keys.push(("filters", Val::Array(vec![2, 3])));
    m.saved(1, &keys);
    m.saved(2, &[("id", Val::Str("f1")), ("name", Val::Str("F1"))]);
    m.saved(3, &[("id", Val::Str("f2")), ("name", Val::Str("F2"))]);
    let root = run(&mut m, 1, false);
    assert_eq!(root, 0);
    assert_eq!(m.log[0], "get_array 1 filters");
    let at = m.pos("set_private_settings 0 13");
    let tail: Vec<&str> = m.log[at + 1..]
        .iter()
        .map(String::as_str)
        .filter(|e| {
            e.starts_with("array_")
                || e.starts_with("create ")
                || e.starts_with("filter_add")
                || e.starts_with("release")
                || e.starts_with("data_release 2")
                || e.starts_with("data_release 3")
                || e.starts_with("data_release 11")
        })
        .collect();
    assert_eq!(tail.len(), 13, "{tail:#?}");
    assert_eq!(tail[0], "array_count 10001");
    assert_eq!(tail[1], "array_item 10001 0");
    assert!(tail[2].starts_with("create 1 canvas=None id=f1 name=F1 "));
    assert!(tail[2].ends_with("private=true"));
    assert_eq!(
        tail[3..6],
        ["filter_add 0 1", "release 1", "data_release 2"]
    );
    assert_eq!(tail[6], "array_item 10001 1");
    assert!(tail[7].starts_with("create 2 canvas=None id=f2 name=F2 "));
    assert_eq!(
        tail[8..13],
        [
            "filter_add 0 2",
            "release 2",
            "data_release 3",
            "array_release 10001",
            "data_release 11",
        ]
    );
}

#[test]
fn nested_filters_load_depth_first() {
    let mut m = Model::new();
    let mut keys = full_input();
    keys.push(("filters", Val::Array(vec![2])));
    m.saved(1, &keys);
    m.saved(
        2,
        &[("id", Val::Str("f")), ("filters", Val::Array(vec![3]))],
    );
    m.saved(3, &[("id", Val::Str("g"))]);
    run(&mut m, 1, false);
    let adds: Vec<&str> = m
        .log
        .iter()
        .map(String::as_str)
        .filter(|e| e.starts_with("filter_add") || e.starts_with("array_release"))
        .collect();
    assert_eq!(
        adds,
        [
            "filter_add 1 2",
            "array_release 10002",
            "filter_add 0 1",
            "array_release 10001",
        ]
    );
}

#[test]
fn no_filters_key_makes_no_array_calls() {
    let mut m = Model::new();
    m.saved(1, &full_input());
    run(&mut m, 1, false);
    assert!(!m.log.iter().any(|e| e.starts_with("array_")));
}
