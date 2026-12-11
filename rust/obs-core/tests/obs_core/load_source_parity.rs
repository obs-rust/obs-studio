//! Tier 3: the original extracted `obs_load_source()` and
//! `obs_load_private_source()` versus the shims on one recording fixture
//! (oracle/source_load_entry.c), through the real-named adapters. The
//! fixture is a pool of saved sources (which keys are saved, their values,
//! their filters) read through `obs_data`'s default rule, and a pool of real
//! `struct obs_source` entries handed out by the creation call, with the
//! case's `owns_info_id`, `default_flags` and output flags in their real
//! fields; every data, array, canvas and source call is recorded in order
//! with its exact arguments, then each created source's unversioned id and
//! private settings. The original calls the C reference's value rules, so
//! the Rust rules are compared at every edge too. Cases: each branch alone
//! (scene and group canvases, versioned-id fallback, owned info id, missing
//! keys, monitoring migration, private settings), value edges, filter trees,
//! and proptest cases.
//!
//! Excluded: a NULL source data, a NULL string from the data getter and a
//! failed creation, outside the original's contract. Mutants show the probe
//! catches each broken step.
use core::ffi::{CStr, c_char, c_void};
use obs_core::ffi::load_source::load_source_bridge;
use proptest::prelude::*;

const POOL: usize = 6;
const SOURCES: usize = 16;

// Keys (bits of `present`, and of `bools` for the bool keys), in
// oracle/source_load_entry.c's `enum lsrc_key` order.
const K_FILTERS: u32 = 0;
const K_ID: u32 = 3;
const K_CANVAS_UUID: u32 = 8;
const K_FLAGS: u32 = 13;
const K_ENABLED: u32 = 14;
const K_MUTED: u32 = 15;
const K_PTM: u32 = 16;
const K_PTT: u32 = 18;
const K_MON_ENABLED: u32 = 23;
const K_PRIVATE: u32 = 24;
const K_COUNT: u32 = 25;
const ALL_KEYS: u32 = (1 << K_COUNT) - 1;

// Texts by index.
const T_EMPTY: u8 = 0;
const T_INPUT: u8 = 1;
const T_SCENE: u8 = 2;
const T_GROUP: u8 = 3;
const T_FILTER_V2: u8 = 4;
const T_CANVAS_FOUND: u8 = 5;
const T_GONE: u8 = 6;

const MONITOR_BY_DEFAULT: u32 = 1 << 11;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Saved {
    prev_ver: i64,
    volume: f64,
    balance: f64,
    sync: i64,
    mixers: i64,
    flags: i64,
    ptm_delay: i64,
    ptt_delay: i64,
    di_mode: i64,
    di_order: i64,
    monitoring_type: i64,
    present: u32,
    bools: u32,
    id: u8,
    vid: u8,
    canvas_uuid: u8,
    filter_count: u8,
    filters: [u8; POOL],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Created {
    caps: u32,
    default_flags: u32,
    owns_info_id: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    saved: [Saved; POOL],
    created: [Created; SOURCES],
    root: u8,
    is_private: bool,
    no_main_canvas: bool,
}

type Load = unsafe extern "C" fn(data: *mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_source_load_entry_probe(public: Load, private: Load, case: *const Case) -> u32;
    fn oracle_source_load_entry_trace(
        public: Option<Load>,
        private: Option<Load>,
        case: *const Case,
        trace: *mut c_char,
        size: usize,
    ) -> bool;
    fn oracle_source_load_entry_adapters() -> bool;
}

unsafe extern "C" fn shim_public(data: *mut c_void) -> *mut c_void {
    // SAFETY: a fixture data handle, on this thread's fixture.
    unsafe { load_source_bridge(data, false) }
}

unsafe extern "C" fn shim_private(data: *mut c_void) -> *mut c_void {
    // SAFETY: as `shim_public`.
    unsafe { load_source_bridge(data, true) }
}

fn probe_with(public: Load, private: Load, case: &Case) -> u32 {
    // SAFETY: the case outlives the call; the oracle arms and frees its own
    // fixture.
    unsafe { oracle_source_load_entry_probe(public, private, case) }
}

fn probe(case: &Case) -> u32 {
    probe_with(shim_public, shim_private, case)
}

fn trace_of(candidate: Option<(Load, Load)>, case: &Case) -> String {
    let mut trace = vec![0 as c_char; 65536];
    let (public, private) = candidate.unzip();
    // SAFETY: the buffer is writable for its size; the oracle writes
    // NUL-terminated text.
    let fits = unsafe {
        oracle_source_load_entry_trace(public, private, case, trace.as_mut_ptr(), trace.len())
    };
    assert!(fits, "the case does not fit the fixture");
    // SAFETY: NUL-terminated by the oracle.
    unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

/// Runs `body` in a child test process: a `todo!()` or panic inside the
/// extern "C" bridge aborts the process, which would hide every other case.
fn isolated(test: &str, body: impl FnOnce()) {
    const CHILD: &str = "OBS_LOAD_SOURCE_PARITY_CHILD";
    if std::env::var_os(CHILD).is_some_and(|v| v == test) {
        body();
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(format!(
            "{}::{test}",
            module_path!().split_once("::").unwrap().1
        ))
        .env(CHILD, test)
        .status()
        .unwrap();
    assert!(status.success(), "{test} failed in its child: {status}");
}

const fn version(major: i64, minor: i64, patch: i64) -> i64 {
    (major << 24) | (minor << 16) | patch
}

/// A saved input with every key but the filters.
fn input() -> Saved {
    Saved {
        prev_ver: version(32, 0, 0),
        volume: 0.5,
        balance: 0.25,
        sync: -40,
        mixers: 5,
        flags: 2,
        ptm_delay: 300,
        ptt_delay: 400,
        di_mode: 4,
        di_order: 1,
        monitoring_type: 0,
        present: ALL_KEYS & !(1 << K_FILTERS) & !(1 << K_CANVAS_UUID),
        bools: (1 << K_MUTED) | (1 << K_PTM) | (1 << K_MON_ENABLED),
        id: T_INPUT,
        vid: T_FILTER_V2,
        canvas_uuid: T_EMPTY,
        filter_count: 0,
        filters: [0; POOL],
    }
}

fn case_with(root: Saved) -> Case {
    let mut case = Case {
        saved: [input(); POOL],
        ..Case::default()
    };
    case.saved[0] = root;
    case
}

fn with_filters(mut case: Case, at: usize, filters: &[u8]) -> Case {
    case.saved[at].present |= 1 << K_FILTERS;
    case.saved[at].filter_count = u8::try_from(filters.len()).unwrap();
    case.saved[at].filters[..filters.len()].copy_from_slice(filters);
    case
}

#[test]
fn real_adapters_read_and_write_the_real_fields() {
    // SAFETY: the oracle arms and frees its own fixture.
    assert!(unsafe { oracle_source_load_entry_adapters() });
}

#[test]
fn original_c_is_the_characterized_load() {
    let trace = trace_of(None, &case_with(input()));
    assert_eq!(
        trace,
        "ga10,filters;gs10,name;gs10,uuid;gs10,id;gs10,versioned_id;go10,settings;\
         go10,hotkeys;gi10,prev_ver;isinput;iginput;\
         C0,-1,filter_v2,src-a,uuid-a,20,30,536870912,-;cr-1;r30;of0;\
         Dd10,volume=4607182418800017408;gd10,volume;V0=1056964608;\
         Dd10,balance=4602678819172646912;gd10,balance;B0=1048576000;gi10,sync;Y0=-40;\
         Di10,mixers=63;gi10,mixers;M0=5;Di10,flags=0;gi10,flags;F0=2;\
         Db10,enabled=1;gb10,enabled;E0=0;Db10,muted=0;gb10,muted;U0=1;\
         Db10,push-to-mute=0;gb10,push-to-mute;Pm0=1;Di10,push-to-mute-delay=0;\
         gi10,push-to-mute-delay;Pd0=300;Db10,push-to-talk=0;gb10,push-to-talk;Pt0=0;\
         Di10,push-to-talk-delay=0;gi10,push-to-talk-delay;PT0=400;gi10,deinterlace_mode;\
         Im0=4;gi10,deinterlace_field_order;Io0=1;gi10,monitoring_type;\
         Db10,monitoring_enabled=0;sb10,monitoring_enabled=0;gb10,monitoring_enabled;O0=0;\
         r70;go10,private_settings;r20;=0|0:orig,40"
    );
}

fn branch_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    // Every key alone missing, then none saved.
    for key in 0..K_COUNT {
        let mut root = input();
        root.present &= !(1 << key);
        cases.push(case_with(root));
    }
    let mut bare = input();
    bare.present = 0;
    cases.push(case_with(bare));
    // Every bool flipped.
    for key in [K_ENABLED, K_MUTED, K_PTM, K_PTT, K_MON_ENABLED] {
        let mut root = input();
        root.bools ^= 1 << key;
        cases.push(case_with(root));
    }
    // Scenes and groups: canvas found, unknown, missing; no main canvas.
    for id in [T_SCENE, T_GROUP] {
        for canvas in [T_CANVAS_FOUND, T_GONE, T_EMPTY] {
            for no_main in [false, true] {
                let mut root = input();
                root.id = id;
                root.present |= 1 << K_CANVAS_UUID;
                root.canvas_uuid = canvas;
                let mut case = case_with(root);
                case.no_main_canvas = no_main;
                cases.push(case);
            }
        }
    }
    // The versioned id empty or missing: the id is used.
    for vid in [T_EMPTY, T_SCENE] {
        let mut root = input();
        root.vid = vid;
        cases.push(case_with(root));
    }
    // An owned info id; default flags and output flags; private load.
    let mut owned = case_with(input());
    owned.created[0].owns_info_id = true;
    cases.push(owned);
    let mut flags = case_with(input());
    flags.saved[0].present &= !(1 << K_FLAGS);
    flags.created[0].default_flags = 0x24;
    flags.created[0].caps = u32::MAX;
    cases.push(flags);
    let mut private = case_with(input());
    private.is_private = true;
    cases.push(private);
    // Monitoring: every version edge with and without monitor-by-default
    // and each saved monitoring type.
    for prev in [
        0,
        version(23, 2, 1),
        version(23, 2, 2),
        version(32, 9, 9),
        version(33, 0, 0),
        version(33, 0, 1),
        -1,
        1 << 40,
    ] {
        for caps in [0, MONITOR_BY_DEFAULT] {
            for monitoring_type in [0, 1, 2, -1, 1 << 32 | 1] {
                let mut root = input();
                root.prev_ver = prev;
                root.monitoring_type = monitoring_type;
                let mut case = case_with(root);
                case.created[0].caps = caps;
                cases.push(case);
            }
        }
    }
    cases
}

fn edge_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (volume, balance) in [
        (-0.0, -0.0),
        (-1.0, -1.0),
        (f64::from(f32::MAX), 1.0),
        (f64::MAX, 2.0),
        (f64::INFINITY, f64::NEG_INFINITY),
        (f64::NAN, f64::NAN),
        (1.0e-46, 0.5),
    ] {
        let mut root = input();
        root.volume = volume;
        root.balance = balance;
        cases.push(case_with(root));
    }
    for (int, small) in [
        (i64::MIN, i64::MIN),
        (i64::MAX, i64::MAX),
        (-1, -1),
        (1 << 32, i64::from(i32::MAX) + 1),
        (0x1_0000_0007, i64::from(i32::MIN) - 1),
    ] {
        let mut root = input();
        root.sync = int;
        root.mixers = int;
        root.flags = int;
        root.ptm_delay = int;
        root.ptt_delay = small;
        root.di_mode = small;
        root.di_order = int;
        root.prev_ver = int;
        cases.push(case_with(root));
    }
    cases
}

fn filter_cases() -> Vec<Case> {
    let plain = case_with(input());
    let mut cases = vec![
        with_filters(plain, 0, &[]),
        with_filters(plain, 0, &[1]),
        with_filters(plain, 0, &[1, 2, 3]),
        with_filters(plain, 0, &[5, 4, 3, 2, 1]),
        with_filters(plain, 0, &[1, 1]),
        with_filters(with_filters(plain, 0, &[1, 2]), 1, &[3, 4]),
    ];
    let mut mixed = with_filters(with_filters(plain, 0, &[1, 2]), 2, &[5]);
    mixed.saved[1].present = 1 << K_ID;
    mixed.saved[2].id = T_SCENE;
    mixed.created[1].owns_info_id = true;
    mixed.created[2].caps = MONITOR_BY_DEFAULT;
    mixed.saved[2].prev_ver = version(20, 0, 0);
    mixed.saved[5].present &= !(1 << K_PRIVATE);
    mixed.is_private = true;
    cases.push(mixed);
    cases
}

fn all_cases() -> Vec<Case> {
    branch_cases()
        .into_iter()
        .chain(edge_cases())
        .chain(filter_cases())
        .collect()
}

#[test]
fn every_branch_and_edge_matches_original_c() {
    isolated("every_branch_and_edge_matches_original_c", || {
        for case in all_cases() {
            assert_eq!(probe(&case), 0, "{case:?}");
        }
    });
}

#[test]
fn the_shim_trace_is_the_original_trace() {
    isolated("the_shim_trace_is_the_original_trace", || {
        for case in filter_cases() {
            assert_eq!(
                trace_of(Some((shim_public, shim_private)), &case),
                trace_of(None, &case)
            );
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// The filters array read last instead of first.
    FiltersLate,
    /// The versioned id used even when empty.
    NoIdFallback,
    /// A group never looks for its canvas.
    SceneOnly,
    /// The canvas kept after the creation.
    KeepsCanvas,
    /// The versioned id given to an owned info id.
    OwnedVersionedId,
    /// The volume default set after the read.
    DefaultLate,
    /// The flags default taken as 0.
    FlagsDefaultZero,
    /// `monitoring_enabled` never stored.
    NoMonitoringStore,
    /// No Monitor Only mute.
    NoMonitorOnlyMute,
    /// The old private settings kept.
    KeepsOldPrivate,
    /// Filters loaded public.
    PublicFilters,
    /// Each filter's item released before the filter is added.
    ItemReleasedEarly,
}

unsafe extern "C" {
    fn obs_source_load_entry_get_array(data: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_load_entry_get_string(data: *mut c_void, name: *const c_char) -> *const c_char;
    fn obs_source_load_entry_get_obj(data: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_load_entry_get_int(data: *mut c_void, name: *const c_char) -> i64;
    fn obs_source_load_entry_get_double(data: *mut c_void, name: *const c_char) -> f64;
    fn obs_source_load_entry_get_bool(data: *mut c_void, name: *const c_char) -> bool;
    fn obs_source_load_entry_set_default_double(data: *mut c_void, name: *const c_char, v: f64);
    fn obs_source_load_entry_set_default_int(data: *mut c_void, name: *const c_char, v: i64);
    fn obs_source_load_entry_set_default_bool(data: *mut c_void, name: *const c_char, v: bool);
    fn obs_source_load_entry_set_bool(data: *mut c_void, name: *const c_char, v: bool);
    fn obs_source_load_entry_type_is_scene(id: *const c_char) -> bool;
    fn obs_source_load_entry_type_is_group(id: *const c_char) -> bool;
    fn obs_source_load_entry_canvas_by_uuid(uuid: *const c_char) -> *mut c_void;
    fn obs_source_load_entry_main_canvas_ref() -> *mut c_void;
    fn obs_source_load_entry_create(
        canvas: *mut c_void,
        id: *const c_char,
        name: *const c_char,
        uuid: *const c_char,
        settings: *mut c_void,
        hotkeys: *mut c_void,
        prev_ver: u32,
        is_private: bool,
    ) -> *mut c_void;
    fn obs_source_load_entry_owns_info_id(source: *const c_void) -> bool;
    fn obs_source_load_entry_set_unversioned_id(source: *mut c_void, id: *const c_char);
    fn obs_source_load_entry_canvas_release(canvas: *mut c_void);
    fn obs_source_load_entry_data_release(data: *mut c_void);
    fn obs_source_load_entry_output_flags(source: *const c_void) -> u32;
    fn obs_source_load_entry_set_volume(source: *mut c_void, v: f32);
    fn obs_source_load_entry_set_balance(source: *mut c_void, v: f32);
    fn obs_source_load_entry_set_sync_offset(source: *mut c_void, v: i64);
    fn obs_source_load_entry_set_audio_mixers(source: *mut c_void, v: u32);
    fn obs_source_load_entry_default_flags(source: *const c_void) -> u32;
    fn obs_source_load_entry_set_flags(source: *mut c_void, v: u32);
    fn obs_source_load_entry_set_enabled(source: *mut c_void, v: bool);
    fn obs_source_load_entry_set_muted(source: *mut c_void, v: bool);
    fn obs_source_load_entry_enable_push_to_mute(source: *mut c_void, v: bool);
    fn obs_source_load_entry_set_push_to_mute_delay(source: *mut c_void, v: u64);
    fn obs_source_load_entry_enable_push_to_talk(source: *mut c_void, v: bool);
    fn obs_source_load_entry_set_push_to_talk_delay(source: *mut c_void, v: u64);
    fn obs_source_load_entry_set_deinterlace_mode(source: *mut c_void, v: i32);
    fn obs_source_load_entry_set_deinterlace_field_order(source: *mut c_void, v: i32);
    fn obs_source_load_entry_set_monitoring_enabled(source: *mut c_void, v: bool);
    fn obs_source_load_entry_private_settings(source: *const c_void) -> *mut c_void;
    fn obs_source_load_entry_set_private_settings(source: *mut c_void, data: *mut c_void);
    fn obs_source_load_entry_data_create() -> *mut c_void;
    fn obs_source_load_entry_array_count(array: *mut c_void) -> usize;
    fn obs_source_load_entry_array_item(array: *mut c_void, index: usize) -> *mut c_void;
    fn obs_source_load_entry_filter_add(source: *mut c_void, filter: *mut c_void);
    fn obs_source_load_entry_release(source: *mut c_void);
    fn obs_source_load_entry_array_release(array: *mut c_void);
}

/// The load written by hand over the adapters, broken as `m` says.
///
/// # Safety
/// The fixture's adapters, on this thread's fixture.
#[allow(clippy::too_many_lines)] // One straight copy of the original, step by step.
unsafe fn load(m: Mutant, data: *mut c_void, is_private: bool) -> *mut c_void {
    use Mutant as M;
    use obs_core::source_load as rules;
    // SAFETY: as the shim, on the fixture.
    unsafe {
        let gs = |key: &CStr| obs_source_load_entry_get_string(data, key.as_ptr());
        let gi = |key: &CStr| obs_source_load_entry_get_int(data, key.as_ptr());
        let gb = |key: &CStr| obs_source_load_entry_get_bool(data, key.as_ptr());
        let mut filters = if m == M::FiltersLate {
            core::ptr::null_mut()
        } else {
            obs_source_load_entry_get_array(data, c"filters".as_ptr())
        };
        let name = gs(c"name");
        let uuid = gs(c"uuid");
        let id = gs(c"id");
        let mut v_id = gs(c"versioned_id");
        let settings = obs_source_load_entry_get_obj(data, c"settings".as_ptr());
        let hotkeys = obs_source_load_entry_get_obj(data, c"hotkeys".as_ptr());
        let prev_ver = rules::prev_ver(gi(c"prev_ver"));
        if m != M::NoIdFallback && *v_id == 0 {
            v_id = id;
        }
        let mut canvas = core::ptr::null_mut();
        let grouped = m != M::SceneOnly && obs_source_load_entry_type_is_group(id);
        if obs_source_load_entry_type_is_scene(id) || grouped {
            canvas = obs_source_load_entry_canvas_by_uuid(gs(c"canvas_uuid"));
            if canvas.is_null() {
                canvas = obs_source_load_entry_main_canvas_ref();
            }
        }
        let source = obs_source_load_entry_create(
            canvas, v_id, name, uuid, settings, hotkeys, prev_ver, is_private,
        );
        if obs_source_load_entry_owns_info_id(source) {
            let owned = if m == M::OwnedVersionedId { v_id } else { id };
            obs_source_load_entry_set_unversioned_id(source, owned);
        }
        if m != M::KeepsCanvas {
            obs_source_load_entry_canvas_release(canvas);
        }
        obs_source_load_entry_data_release(hotkeys);
        let caps = obs_source_load_entry_output_flags(source);
        if m != M::DefaultLate {
            obs_source_load_entry_set_default_double(data, c"volume".as_ptr(), 1.0);
        }
        let volume = obs_source_load_entry_get_double(data, c"volume".as_ptr());
        if m == M::DefaultLate {
            obs_source_load_entry_set_default_double(data, c"volume".as_ptr(), 1.0);
        }
        obs_source_load_entry_set_volume(source, rules::volume(volume));
        obs_source_load_entry_set_default_double(data, c"balance".as_ptr(), 0.5);
        let balance = obs_source_load_entry_get_double(data, c"balance".as_ptr());
        obs_source_load_entry_set_balance(source, rules::balance(balance));
        obs_source_load_entry_set_sync_offset(source, gi(c"sync"));
        obs_source_load_entry_set_default_int(data, c"mixers".as_ptr(), 0x3F);
        // `(uint32_t)` of the saved int64: its low 32 bits.
        let low = |v: i64| v as u32;
        obs_source_load_entry_set_audio_mixers(source, low(gi(c"mixers")));
        let default_flags = if m == M::FlagsDefaultZero {
            0
        } else {
            obs_source_load_entry_default_flags(source)
        };
        obs_source_load_entry_set_default_int(data, c"flags".as_ptr(), i64::from(default_flags));
        obs_source_load_entry_set_flags(source, low(gi(c"flags")));
        obs_source_load_entry_set_default_bool(data, c"enabled".as_ptr(), true);
        obs_source_load_entry_set_enabled(source, gb(c"enabled"));
        obs_source_load_entry_set_default_bool(data, c"muted".as_ptr(), false);
        obs_source_load_entry_set_muted(source, gb(c"muted"));
        obs_source_load_entry_set_default_bool(data, c"push-to-mute".as_ptr(), false);
        obs_source_load_entry_enable_push_to_mute(source, gb(c"push-to-mute"));
        obs_source_load_entry_set_default_int(data, c"push-to-mute-delay".as_ptr(), 0);
        obs_source_load_entry_set_push_to_mute_delay(
            source,
            rules::delay(gi(c"push-to-mute-delay")),
        );
        obs_source_load_entry_set_default_bool(data, c"push-to-talk".as_ptr(), false);
        obs_source_load_entry_enable_push_to_talk(source, gb(c"push-to-talk"));
        obs_source_load_entry_set_default_int(data, c"push-to-talk-delay".as_ptr(), 0);
        obs_source_load_entry_set_push_to_talk_delay(
            source,
            rules::delay(gi(c"push-to-talk-delay")),
        );
        obs_source_load_entry_set_deinterlace_mode(
            source,
            rules::deinterlace_mode(gi(c"deinterlace_mode")),
        );
        obs_source_load_entry_set_deinterlace_field_order(
            source,
            low(gi(c"deinterlace_field_order")).cast_signed(),
        );
        let monitoring_type = gi(c"monitoring_type");
        let plan = rules::monitoring_migration(prev_ver, caps, monitoring_type);
        if plan.set_mixers {
            obs_source_load_entry_set_audio_mixers(source, plan.mixers);
        }
        obs_source_load_entry_set_default_bool(data, c"monitoring_enabled".as_ptr(), false);
        if plan.store_enabled && m != M::NoMonitoringStore {
            obs_source_load_entry_set_bool(data, c"monitoring_enabled".as_ptr(), plan.enabled);
        }
        obs_source_load_entry_set_monitoring_enabled(source, gb(c"monitoring_enabled"));
        if m != M::NoMonitorOnlyMute && rules::monitor_only_mutes(prev_ver, caps, monitoring_type) {
            obs_source_load_entry_set_muted(source, true);
        }
        if m != M::KeepsOldPrivate {
            obs_source_load_entry_data_release(obs_source_load_entry_private_settings(source));
            let saved = obs_source_load_entry_get_obj(data, c"private_settings".as_ptr());
            obs_source_load_entry_set_private_settings(source, saved);
            if saved.is_null() {
                obs_source_load_entry_set_private_settings(
                    source,
                    obs_source_load_entry_data_create(),
                );
            }
        }
        if m == M::FiltersLate {
            filters = obs_source_load_entry_get_array(data, c"filters".as_ptr());
        }
        if !filters.is_null() {
            let count = obs_source_load_entry_array_count(filters);
            for i in 0..count {
                let item = obs_source_load_entry_array_item(filters, i);
                if m == M::ItemReleasedEarly {
                    obs_source_load_entry_data_release(item);
                }
                let filter = load(m, item, m != M::PublicFilters);
                obs_source_load_entry_filter_add(source, filter);
                obs_source_load_entry_release(filter);
                if m != M::ItemReleasedEarly {
                    obs_source_load_entry_data_release(item);
                }
            }
            obs_source_load_entry_array_release(filters);
        }
        obs_source_load_entry_data_release(settings);
        source
    }
}

macro_rules! mutant_fns {
    ($($public:ident, $private:ident => $mutant:expr),* $(,)?) => {
        $(
            unsafe extern "C" fn $public(data: *mut c_void) -> *mut c_void {
                // SAFETY: on the fixture.
                unsafe { load($mutant, data, false) }
            }
            unsafe extern "C" fn $private(data: *mut c_void) -> *mut c_void {
                // SAFETY: on the fixture.
                unsafe { load($mutant, data, true) }
            }
        )*
    };
}

mutant_fns! {
    filters_late, filters_late_p => Mutant::FiltersLate,
    no_id_fallback, no_id_fallback_p => Mutant::NoIdFallback,
    scene_only, scene_only_p => Mutant::SceneOnly,
    keeps_canvas, keeps_canvas_p => Mutant::KeepsCanvas,
    owned_versioned_id, owned_versioned_id_p => Mutant::OwnedVersionedId,
    default_late, default_late_p => Mutant::DefaultLate,
    flags_default_zero, flags_default_zero_p => Mutant::FlagsDefaultZero,
    no_monitoring_store, no_monitoring_store_p => Mutant::NoMonitoringStore,
    no_monitor_only_mute, no_monitor_only_mute_p => Mutant::NoMonitorOnlyMute,
    keeps_old_private, keeps_old_private_p => Mutant::KeepsOldPrivate,
    public_filters, public_filters_p => Mutant::PublicFilters,
    item_released_early, item_released_early_p => Mutant::ItemReleasedEarly,
}

#[test]
fn mutants_are_caught() {
    isolated("mutants_are_caught", || {
        let cases = all_cases();
        for (name, public, private) in [
            ("filters_late", filters_late as Load, filters_late_p as Load),
            ("no_id_fallback", no_id_fallback, no_id_fallback_p),
            ("scene_only", scene_only, scene_only_p),
            ("keeps_canvas", keeps_canvas, keeps_canvas_p),
            (
                "owned_versioned_id",
                owned_versioned_id,
                owned_versioned_id_p,
            ),
            ("default_late", default_late, default_late_p),
            (
                "flags_default_zero",
                flags_default_zero,
                flags_default_zero_p,
            ),
            (
                "no_monitoring_store",
                no_monitoring_store,
                no_monitoring_store_p,
            ),
            (
                "no_monitor_only_mute",
                no_monitor_only_mute,
                no_monitor_only_mute_p,
            ),
            ("keeps_old_private", keeps_old_private, keeps_old_private_p),
            ("public_filters", public_filters, public_filters_p),
            (
                "item_released_early",
                item_released_early,
                item_released_early_p,
            ),
        ] {
            assert!(
                cases
                    .iter()
                    .any(|case| probe_with(public, private, case) != 0),
                "mutant {name} survived"
            );
        }
        for case in &cases {
            assert_eq!(probe(case), 0);
        }
    });
}

/// Any double with every NaN made the quiet default one.
fn quiet_f64() -> impl Strategy<Value = f64> {
    any::<f64>().prop_map(|v| if v.is_nan() { f64::NAN } else { v })
}

fn saved_strategy() -> impl Strategy<Value = Saved> {
    (
        (
            any::<i64>(),
            quiet_f64(),
            quiet_f64(),
            any::<i64>(),
            any::<i64>(),
        ),
        (
            any::<i64>(),
            any::<i64>(),
            any::<i64>(),
            any::<i64>(),
            any::<i64>(),
        ),
        (-2i64..4, 0..=ALL_KEYS, any::<u32>()),
        (0..7u8, 0..7u8, 0..7u8),
    )
        .prop_map(
            |(
                (prev_ver, volume, balance, sync, mixers),
                (flags, ptm_delay, ptt_delay, di_mode, di_order),
                (monitoring_type, present, bools),
                (id, vid, canvas_uuid),
            )| Saved {
                prev_ver,
                volume,
                balance,
                sync,
                mixers,
                flags,
                ptm_delay,
                ptt_delay,
                di_mode,
                di_order,
                monitoring_type,
                present,
                bools,
                id,
                vid,
                canvas_uuid,
                filter_count: 0,
                filters: [0; POOL],
            },
        )
}

fn created_strategy() -> impl Strategy<Value = Created> {
    (
        prop_oneof![Just(0u32), Just(MONITOR_BY_DEFAULT), any::<u32>()],
        any::<u32>(),
        any::<bool>(),
    )
        .prop_map(|(caps, default_flags, owns_info_id)| Created {
            caps,
            default_flags,
            owns_info_id,
        })
}

#[test]
fn any_saved_tree_matches_original_c() {
    isolated("any_saved_tree_matches_original_c", || {
        let config = ProptestConfig {
            cases: obs_c_oracle::parity::cases(256),
            failure_persistence: None,
            ..ProptestConfig::default()
        };
        // Filters only of later pool entries, so every tree is finite.
        let strategy = (
            proptest::collection::vec(saved_strategy(), POOL),
            proptest::collection::vec(proptest::collection::vec(0..POOL as u8, 0..=2), POOL),
            proptest::collection::vec(created_strategy(), SOURCES),
            (any::<bool>(), any::<bool>()),
        );
        proptest::test_runner::TestRunner::new(config)
            .run(
                &strategy,
                |(saved, lists, created, (is_private, no_main))| {
                    let mut case = Case {
                        is_private,
                        no_main_canvas: no_main,
                        ..Case::default()
                    };
                    case.created.copy_from_slice(&created);
                    for (at, (entry, list)) in saved.iter().zip(&lists).enumerate() {
                        case.saved[at] = *entry;
                        let later: Vec<u8> = list
                            .iter()
                            .copied()
                            .filter(|&f| usize::from(f) > at)
                            .collect();
                        if !later.is_empty() {
                            case = with_filters(case, at, &later);
                        }
                    }
                    let result = probe(&case);
                    // A tree with more loads than the fixture's sources is
                    // skipped, not failed.
                    prop_assume!(result != 0x100);
                    prop_assert_eq!(result, 0, "{:?}", case);
                    Ok(())
                },
            )
            .unwrap();
    });
}
