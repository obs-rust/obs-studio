//! Tier 1: `obs_save_source()` (#6549) over a recording model of a source
//! tree. The model hands out numbered data, arrays and canvases, records
//! every read and call in order, and keeps the keys each data receives, so
//! the tests pin the original's read order (all reads before the source's own
//! save callback), the key order and values, the hotkey replacement, the
//! canvas and transition branches, and the filter walk: references taken
//! under the filter mutex, a source with none left skipped, saves in reverse
//! order after the unlock, each pushed, released and dereferenced, and the
//! `filters` key only when a filter was kept. The unchanged C tests that
//! save a source (`test_save_sources`, `test_source_filter_backup`,
//! `test_source_transition_restore`, ...) run on both libraries in Tier 2.
use core::ffi::CStr;
use obs_core::source_save::{Host, save_source};
use obs_core::version::LIBOBS_API_VER;

#[derive(Clone, Debug, PartialEq)]
enum Val {
    Int(i64),
    Str(Option<String>),
    Obj(u32),
    Double(f64),
    Bool(bool),
    Array(u32),
}

#[derive(Clone, Default)]
struct Src {
    name: String,
    settings: u32,
    hotkey_data: u32,
    private_settings: u32,
    volume: f32,
    balance: f32,
    mixers: u32,
    sync: i64,
    flags: u32,
    enabled: bool,
    muted: bool,
    ptm: bool,
    ptm_delay: u64,
    ptt: bool,
    ptt_delay: u64,
    monitoring: bool,
    di_mode: i32,
    di_order: i32,
    canvas: Option<u32>,
    hotkeys: Option<u32>,
    /// Hotkey data the source's save callback stores in the field.
    saved_hotkey_data: Option<u32>,
    transition: bool,
    filters: Vec<usize>,
    dying: bool,
}

#[derive(Default)]
struct Model {
    sources: Vec<Src>,
    log: Vec<String>,
    /// Keys set on each data this save created, by data number.
    data: Vec<(u32, Vec<(String, Val)>)>,
    /// Items pushed into each array, by array number.
    arrays: Vec<(u32, Vec<u32>)>,
    next: u32,
    locked: Vec<usize>,
}

impl Model {
    fn new(sources: Vec<Src>) -> Self {
        Self {
            sources,
            next: 1000,
            ..Self::default()
        }
    }
    fn ev(&mut self, text: String) {
        self.log.push(text);
    }
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }
    fn src_name(&self, source: usize) -> String {
        self.sources[source].name.clone()
    }
    fn set(&mut self, data: u32, name: &CStr, value: Val) {
        let key = name.to_str().unwrap().to_owned();
        self.ev(format!("set {data} {key}"));
        match self.data.iter_mut().find(|(d, _)| *d == data) {
            Some((_, keys)) => keys.push((key, value)),
            None => panic!("set on data {data} this save did not create"),
        }
    }
    fn keys_of(&self, data: u32) -> Vec<(String, Val)> {
        self.data
            .iter()
            .find(|(d, _)| *d == data)
            .unwrap()
            .1
            .clone()
    }
    fn key_names(&self, data: u32) -> Vec<String> {
        self.keys_of(data).into_iter().map(|(k, _)| k).collect()
    }
    fn value(&self, data: u32, key: &str) -> Option<Val> {
        self.keys_of(data)
            .into_iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
}

impl Host for Model {
    type Source = usize;
    type Data = u32;
    type Array = u32;
    type Canvas = u32;
    type Str = Option<&'static str>;

    fn array_create(&mut self) -> u32 {
        let id = self.id();
        self.arrays.push((id, Vec::new()));
        self.ev(format!("array_create {id}"));
        id
    }
    fn data_create(&mut self) -> u32 {
        let id = self.id();
        self.data.push((id, Vec::new()));
        self.ev(format!("data_create {id}"));
        id
    }
    fn settings(&mut self, s: usize) -> u32 {
        self.ev(format!("settings {}", self.src_name(s)));
        self.sources[s].settings
    }
    fn hotkey_data(&mut self, s: usize) -> u32 {
        self.ev(format!("hotkey_data {}", self.src_name(s)));
        self.sources[s].hotkey_data
    }
    fn volume(&mut self, s: usize) -> f32 {
        self.ev(format!("volume {}", self.src_name(s)));
        self.sources[s].volume
    }
    fn balance(&mut self, s: usize) -> f32 {
        self.ev(format!("balance {}", self.src_name(s)));
        self.sources[s].balance
    }
    fn mixers(&mut self, s: usize) -> u32 {
        self.ev(format!("mixers {}", self.src_name(s)));
        self.sources[s].mixers
    }
    fn sync_offset(&mut self, s: usize) -> i64 {
        self.ev(format!("sync {}", self.src_name(s)));
        self.sources[s].sync
    }
    fn flags(&mut self, s: usize) -> u32 {
        self.ev(format!("flags {}", self.src_name(s)));
        self.sources[s].flags
    }
    fn name(&mut self, s: usize) -> Option<&'static str> {
        self.ev(format!("name {}", self.src_name(s)));
        Some(self.sources[s].name.clone().leak())
    }
    fn uuid(&mut self, s: usize) -> Option<&'static str> {
        self.ev(format!("uuid {}", self.src_name(s)));
        Some(format!("uuid-{}", self.sources[s].name).leak())
    }
    fn unversioned_id(&mut self, s: usize) -> Option<&'static str> {
        self.ev(format!("unversioned_id {}", self.src_name(s)));
        Some("kind")
    }
    fn versioned_id(&mut self, s: usize) -> Option<&'static str> {
        self.ev(format!("versioned_id {}", self.src_name(s)));
        Some("kind_v2")
    }
    fn enabled(&mut self, s: usize) -> bool {
        self.ev(format!("enabled {}", self.src_name(s)));
        self.sources[s].enabled
    }
    fn muted(&mut self, s: usize) -> bool {
        self.ev(format!("muted {}", self.src_name(s)));
        self.sources[s].muted
    }
    fn push_to_mute(&mut self, s: usize) -> bool {
        self.ev(format!("ptm {}", self.src_name(s)));
        self.sources[s].ptm
    }
    fn push_to_mute_delay(&mut self, s: usize) -> u64 {
        self.ev(format!("ptm_delay {}", self.src_name(s)));
        self.sources[s].ptm_delay
    }
    fn push_to_talk(&mut self, s: usize) -> bool {
        self.ev(format!("ptt {}", self.src_name(s)));
        self.sources[s].ptt
    }
    fn push_to_talk_delay(&mut self, s: usize) -> u64 {
        self.ev(format!("ptt_delay {}", self.src_name(s)));
        self.sources[s].ptt_delay
    }
    fn monitoring(&mut self, s: usize) -> bool {
        self.ev(format!("monitoring {}", self.src_name(s)));
        self.sources[s].monitoring
    }
    fn deinterlace_mode(&mut self, s: usize) -> i32 {
        self.ev(format!("di_mode {}", self.src_name(s)));
        self.sources[s].di_mode
    }
    fn deinterlace_field_order(&mut self, s: usize) -> i32 {
        self.ev(format!("di_order {}", self.src_name(s)));
        self.sources[s].di_order
    }
    fn canvas(&mut self, s: usize) -> Option<u32> {
        self.ev(format!("canvas {}", self.src_name(s)));
        self.sources[s].canvas
    }
    fn source_save(&mut self, s: usize) {
        self.ev(format!("source_save {}", self.src_name(s)));
        if let Some(data) = self.sources[s].saved_hotkey_data {
            self.sources[s].hotkey_data = data;
        }
    }
    fn hotkeys_save(&mut self, s: usize) -> Option<u32> {
        self.ev(format!("hotkeys_save {}", self.src_name(s)));
        self.sources[s].hotkeys
    }
    fn swap_hotkey_data(&mut self, s: usize, data: u32) -> u32 {
        self.ev(format!("swap_hotkey_data {} {data}", self.src_name(s)));
        core::mem::replace(&mut self.sources[s].hotkey_data, data)
    }
    fn data_release(&mut self, data: u32) {
        self.ev(format!("data_release {data}"));
    }
    fn set_int(&mut self, data: u32, name: &'static CStr, value: i64) {
        self.set(data, name, Val::Int(value));
    }
    fn set_string(&mut self, data: u32, name: &'static CStr, value: Option<&'static str>) {
        self.set(data, name, Val::Str(value.map(str::to_owned)));
    }
    fn set_obj(&mut self, data: u32, name: &'static CStr, obj: u32) {
        self.set(data, name, Val::Obj(obj));
    }
    fn set_double(&mut self, data: u32, name: &'static CStr, value: f64) {
        self.set(data, name, Val::Double(value));
    }
    fn set_bool(&mut self, data: u32, name: &'static CStr, value: bool) {
        self.set(data, name, Val::Bool(value));
    }
    fn set_array(&mut self, data: u32, name: &'static CStr, array: u32) {
        self.set(data, name, Val::Array(array));
    }
    fn canvas_uuid(&mut self, canvas: u32) -> Option<&'static str> {
        self.ev(format!("canvas_uuid {canvas}"));
        Some(format!("canvas-{canvas}").leak())
    }
    fn canvas_release(&mut self, canvas: u32) {
        self.ev(format!("canvas_release {canvas}"));
    }
    fn private_settings(&mut self, s: usize) -> u32 {
        self.ev(format!("private_settings {}", self.src_name(s)));
        self.sources[s].private_settings
    }
    fn is_transition(&mut self, s: usize) -> bool {
        self.ev(format!("is_transition {}", self.src_name(s)));
        self.sources[s].transition
    }
    fn transition_save(&mut self, s: usize, data: u32) {
        self.ev(format!("transition_save {} {data}", self.src_name(s)));
    }
    fn filter_lock(&mut self, s: usize) {
        self.locked.push(s);
        self.ev(format!("lock {}", self.src_name(s)));
    }
    fn filter_unlock(&mut self, s: usize) {
        assert_eq!(self.locked.pop(), Some(s), "unlock without its lock");
        self.ev(format!("unlock {}", self.src_name(s)));
    }
    fn filter_count(&mut self, s: usize) -> usize {
        self.sources[s].filters.len()
    }
    fn filter_at(&mut self, s: usize, index: usize) -> usize {
        self.sources[s].filters[index]
    }
    fn get_ref(&mut self, f: usize) -> Option<usize> {
        assert!(!self.locked.is_empty(), "get_ref outside the filter mutex");
        self.ev(format!("get_ref {}", self.src_name(f)));
        (!self.sources[f].dying).then_some(f)
    }
    fn release(&mut self, f: usize) {
        self.ev(format!("release {}", self.src_name(f)));
    }
    fn array_push(&mut self, array: u32, data: u32) {
        self.ev(format!("push {array} {data}"));
        self.arrays
            .iter_mut()
            .find(|(a, _)| *a == array)
            .unwrap()
            .1
            .push(data);
    }
    fn array_release(&mut self, array: u32) {
        self.ev(format!("array_release {array}"));
    }
}

fn src(name: &str, base: u32) -> Src {
    Src {
        name: name.to_owned(),
        settings: base + 1,
        hotkey_data: base + 2,
        private_settings: base + 3,
        volume: 0.5,
        balance: 0.25,
        mixers: 0x3f,
        sync: -7,
        flags: 4,
        enabled: true,
        di_mode: 3,
        di_order: 1,
        ..Src::default()
    }
}

const PLAIN_KEYS: &[&str] = &[
    "prev_ver",
    "name",
    "uuid",
    "id",
    "versioned_id",
    "settings",
    "mixers",
    "sync",
    "flags",
    "volume",
    "balance",
    "enabled",
    "muted",
    "push-to-mute",
    "push-to-mute-delay",
    "push-to-talk",
    "push-to-talk-delay",
    "hotkeys",
    "deinterlace_mode",
    "deinterlace_field_order",
    "monitoring_type",
    "monitoring_enabled",
    "private_settings",
];

fn reads(name: &str) -> Vec<String> {
    [
        "settings",
        "hotkey_data",
        "volume",
        "balance",
        "mixers",
        "sync",
        "flags",
        "name",
        "uuid",
        "unversioned_id",
        "versioned_id",
        "enabled",
        "muted",
        "ptm",
        "ptm_delay",
        "ptt",
        "ptt_delay",
        "monitoring",
        "di_mode",
        "di_order",
        "canvas",
    ]
    .iter()
    .map(|r| format!("{r} {name}"))
    .collect()
}

#[test]
fn plain_source_writes_every_key_in_order_with_its_value() {
    let mut m = Model::new(vec![src("a", 10)]);
    let data = save_source(&mut m, 0);
    assert_eq!(m.key_names(data), PLAIN_KEYS);
    assert_eq!(
        m.value(data, "prev_ver"),
        Some(Val::Int(i64::from(LIBOBS_API_VER)))
    );
    assert_eq!(m.value(data, "name"), Some(Val::Str(Some("a".into()))));
    assert_eq!(m.value(data, "uuid"), Some(Val::Str(Some("uuid-a".into()))));
    assert_eq!(m.value(data, "id"), Some(Val::Str(Some("kind".into()))));
    assert_eq!(
        m.value(data, "versioned_id"),
        Some(Val::Str(Some("kind_v2".into())))
    );
    assert_eq!(m.value(data, "settings"), Some(Val::Obj(11)));
    assert_eq!(m.value(data, "mixers"), Some(Val::Int(0x3f)));
    assert_eq!(m.value(data, "sync"), Some(Val::Int(-7)));
    assert_eq!(m.value(data, "flags"), Some(Val::Int(4)));
    assert_eq!(m.value(data, "volume"), Some(Val::Double(0.5)));
    assert_eq!(m.value(data, "balance"), Some(Val::Double(0.25)));
    assert_eq!(m.value(data, "enabled"), Some(Val::Bool(true)));
    assert_eq!(m.value(data, "muted"), Some(Val::Bool(false)));
    assert_eq!(m.value(data, "hotkeys"), Some(Val::Obj(12)));
    assert_eq!(m.value(data, "deinterlace_mode"), Some(Val::Int(3)));
    assert_eq!(m.value(data, "deinterlace_field_order"), Some(Val::Int(1)));
    assert_eq!(m.value(data, "monitoring_type"), Some(Val::Int(0)));
    assert_eq!(m.value(data, "monitoring_enabled"), Some(Val::Bool(false)));
    assert_eq!(m.value(data, "private_settings"), Some(Val::Obj(13)));
}

#[test]
fn every_read_comes_before_the_save_callbacks_in_the_c_order() {
    let mut m = Model::new(vec![src("a", 10)]);
    let data = save_source(&mut m, 0);
    let mut expected = vec!["array_create 1001".to_owned(), "data_create 1002".into()];
    expected.extend(reads("a"));
    expected.push("source_save a".into());
    expected.push("hotkeys_save a".into());
    assert_eq!(m.log[..expected.len()], expected[..]);
    assert_eq!(data, 1002);
}

#[test]
fn the_save_ends_with_the_transition_check_the_filter_walk_and_two_releases() {
    let mut m = Model::new(vec![src("a", 10)]);
    save_source(&mut m, 0);
    let n = m.log.len();
    assert_eq!(
        m.log[n - 7..],
        [
            "private_settings a",
            "set 1002 private_settings",
            "is_transition a",
            "lock a",
            "unlock a",
            "data_release 11",
            "array_release 1001",
        ]
    );
}

#[test]
fn new_hotkey_data_replaces_the_one_read_before_the_callbacks() {
    let mut a = src("a", 10);
    a.hotkeys = Some(77);
    let mut m = Model::new(vec![a]);
    let data = save_source(&mut m, 0);
    let at = m.log.iter().position(|e| e == "hotkeys_save a").unwrap();
    assert_eq!(
        m.log[at + 1..at + 3],
        ["swap_hotkey_data a 77", "data_release 12"]
    );
    assert_eq!(m.sources[0].hotkey_data, 77);
    assert_eq!(m.value(data, "hotkeys"), Some(Val::Obj(77)));
}

/// #8421: the data released is the one the swap took out of the field, not
/// the one read before the callbacks.
#[test]
fn new_hotkey_data_releases_the_data_it_replaces() {
    let mut a = src("a", 10);
    a.hotkeys = Some(77);
    a.saved_hotkey_data = Some(55);
    let mut m = Model::new(vec![a]);
    let data = save_source(&mut m, 0);
    let at = m.log.iter().position(|e| e == "hotkeys_save a").unwrap();
    assert_eq!(
        m.log[at + 1..at + 3],
        ["swap_hotkey_data a 77", "data_release 55"]
    );
    assert!(!m.log.iter().any(|e| e == "data_release 12"));
    assert_eq!(m.sources[0].hotkey_data, 77);
    assert_eq!(m.value(data, "hotkeys"), Some(Val::Obj(77)));
}

#[test]
fn no_hotkey_data_leaves_the_source_alone() {
    let mut m = Model::new(vec![src("a", 10)]);
    save_source(&mut m, 0);
    assert!(!m.log.iter().any(|e| e.starts_with("swap_hotkey_data")));
    assert!(!m.log.iter().any(|e| e == "data_release 12"));
    assert_eq!(m.sources[0].hotkey_data, 12);
}

#[test]
fn a_canvas_adds_its_uuid_after_monitoring_and_is_released_once() {
    let mut a = src("a", 10);
    a.canvas = Some(5);
    let mut m = Model::new(vec![a]);
    let data = save_source(&mut m, 0);
    let mut keys: Vec<String> = PLAIN_KEYS.iter().map(|s| s.to_string()).collect();
    keys.insert(keys.len() - 1, "canvas_uuid".into());
    assert_eq!(m.key_names(data), keys);
    assert_eq!(
        m.value(data, "canvas_uuid"),
        Some(Val::Str(Some("canvas-5".into())))
    );
    let at = m
        .log
        .iter()
        .position(|e| e == "set 1002 monitoring_enabled")
        .unwrap();
    assert_eq!(
        m.log[at + 1..at + 4],
        ["canvas_uuid 5", "set 1002 canvas_uuid", "canvas_release 5"]
    );
    assert_eq!(
        m.log
            .iter()
            .filter(|e| e.starts_with("canvas_release"))
            .count(),
        1
    );
}

#[test]
fn a_transition_saves_its_state_into_the_new_data_after_private_settings() {
    let mut a = src("a", 10);
    a.transition = true;
    let mut m = Model::new(vec![a]);
    save_source(&mut m, 0);
    let at = m.log.iter().position(|e| e == "is_transition a").unwrap();
    assert_eq!(m.log[at - 1], "set 1002 private_settings");
    assert_eq!(m.log[at + 1], "transition_save a 1002");
    assert_eq!(m.log[at + 2], "lock a");
}

#[test]
fn values_convert_as_the_c_does() {
    let mut a = src("a", 10);
    a.mixers = u32::MAX;
    a.flags = u32::MAX;
    a.sync = i64::MIN;
    a.ptm = true;
    a.ptm_delay = u64::MAX;
    a.ptt = true;
    a.ptt_delay = 1 << 63;
    a.monitoring = true;
    a.di_mode = -1;
    a.di_order = i32::MAX;
    a.volume = f32::MIN_POSITIVE;
    a.balance = -0.0;
    let mut m = Model::new(vec![a]);
    let d = save_source(&mut m, 0);
    assert_eq!(m.value(d, "mixers"), Some(Val::Int(4_294_967_295)));
    assert_eq!(m.value(d, "flags"), Some(Val::Int(4_294_967_295)));
    assert_eq!(m.value(d, "sync"), Some(Val::Int(i64::MIN)));
    assert_eq!(m.value(d, "push-to-mute"), Some(Val::Bool(true)));
    assert_eq!(m.value(d, "push-to-mute-delay"), Some(Val::Int(-1)));
    assert_eq!(m.value(d, "push-to-talk"), Some(Val::Bool(true)));
    assert_eq!(m.value(d, "push-to-talk-delay"), Some(Val::Int(i64::MIN)));
    assert_eq!(m.value(d, "monitoring_type"), Some(Val::Int(2)));
    assert_eq!(m.value(d, "monitoring_enabled"), Some(Val::Bool(true)));
    assert_eq!(m.value(d, "deinterlace_mode"), Some(Val::Int(-1)));
    assert_eq!(
        m.value(d, "deinterlace_field_order"),
        Some(Val::Int(i64::from(i32::MAX)))
    );
    assert_eq!(
        m.value(d, "volume"),
        Some(Val::Double(f64::from(f32::MIN_POSITIVE)))
    );
    match m.value(d, "balance") {
        Some(Val::Double(b)) => assert!(b == 0.0 && b.is_sign_negative()),
        other => panic!("balance {other:?}"),
    }
}

#[test]
fn filters_are_referenced_under_the_lock_and_saved_in_reverse_after_it() {
    let mut m = Model::new(vec![
        src("a", 10),
        src("f1", 20),
        src("f2", 30),
        src("f3", 40),
    ]);
    m.sources[0].filters = vec![1, 2, 3];
    let data = save_source(&mut m, 0);
    let lock = m.log.iter().position(|e| e == "lock a").unwrap();
    assert_eq!(
        m.log[lock..lock + 5],
        [
            "lock a",
            "get_ref f1",
            "get_ref f2",
            "get_ref f3",
            "unlock a"
        ]
    );
    // Each filter's save starts with its own data, then push, release, deref.
    let saves: Vec<_> = m
        .log
        .iter()
        .filter(|e| e.starts_with("source_save f"))
        .cloned()
        .collect();
    assert_eq!(
        saves,
        ["source_save f3", "source_save f2", "source_save f1"]
    );
    let filters = m.value(data, "filters");
    assert_eq!(filters, Some(Val::Array(1001)));
    let pushed = &m.arrays.iter().find(|(a, _)| *a == 1001).unwrap().1;
    assert_eq!(pushed.len(), 3);
    for (filter, pushed) in ["f3", "f2", "f1"].iter().zip(pushed) {
        let at = m
            .log
            .iter()
            .position(|e| e == &format!("push 1001 {pushed}"))
            .unwrap();
        assert_eq!(m.log[at + 1], format!("data_release {pushed}"));
        assert_eq!(m.log[at + 2], format!("release {filter}"));
        assert_eq!(
            m.value(*pushed, "name"),
            Some(Val::Str(Some((*filter).to_owned())))
        );
    }
    assert_eq!(m.key_names(data).last().unwrap(), "filters");
    let n = m.log.len();
    assert_eq!(m.log[n - 3], "set 1002 filters");
    assert_eq!(m.log[n - 2..], ["data_release 11", "array_release 1001"]);
}

#[test]
fn a_filter_with_no_reference_left_is_skipped() {
    let mut m = Model::new(vec![src("a", 10), src("f1", 20), src("f2", 30)]);
    m.sources[0].filters = vec![1, 2];
    m.sources[1].dying = true;
    let data = save_source(&mut m, 0);
    assert!(m.log.iter().any(|e| e == "get_ref f1"));
    assert!(!m.log.iter().any(|e| e == "source_save f1"));
    assert!(!m.log.iter().any(|e| e == "release f1"));
    assert_eq!(m.arrays[0].1.len(), 1);
    assert_eq!(m.value(data, "filters"), Some(Val::Array(1001)));
}

#[test]
fn no_kept_filter_sets_no_filters_key() {
    let mut m = Model::new(vec![src("a", 10), src("f1", 20)]);
    m.sources[0].filters = vec![1];
    m.sources[1].dying = true;
    let data = save_source(&mut m, 0);
    assert_eq!(m.key_names(data), PLAIN_KEYS);
    assert!(m.log.iter().any(|e| e == "array_release 1001"));
}

#[test]
fn a_filter_s_own_filters_are_saved_into_its_data() {
    let mut m = Model::new(vec![src("a", 10), src("f1", 20), src("g1", 30)]);
    m.sources[0].filters = vec![1];
    m.sources[1].filters = vec![2];
    let data = save_source(&mut m, 0);
    let outer = &m.arrays.iter().find(|(a, _)| *a == 1001).unwrap().1;
    let f1 = outer[0];
    let Some(Val::Array(inner)) = m.value(f1, "filters") else {
        panic!("f1 has no filters key");
    };
    let g1 = m.arrays.iter().find(|(a, _)| *a == inner).unwrap().1[0];
    assert_eq!(m.value(g1, "name"), Some(Val::Str(Some("g1".into()))));
    assert_eq!(m.value(data, "filters"), Some(Val::Array(1001)));
    // Every array made is released once.
    for (array, _) in &m.arrays {
        let n = m
            .log
            .iter()
            .filter(|e| **e == format!("array_release {array}"))
            .count();
        assert_eq!(n, 1, "array {array}");
    }
}
