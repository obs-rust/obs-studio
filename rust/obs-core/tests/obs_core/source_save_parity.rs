//! Tier 3: the original extracted `obs_save_source()` versus the shim on
//! one recording fixture (oracle/source_save.c), through the real-named
//! adapters. The fixture is a pool of real `struct obs_source` entries with
//! the case's hotkey data, private settings, ids, type and filter lists in
//! their real fields; every getter, data and array call, the save and
//! hotkey callbacks, the canvas and transition calls, the filter mutex and
//! the filter references are recorded in order with their exact arguments.
//! A source's save callback can edit the fields read directly, which pins
//! each such read before or after it. Cases: each branch alone (canvas,
//! hotkeys, transition, NULL hotkey data, NULL strings), value edges, filter
//! lists with dying filters and nested filters, and proptest trees.
//!
//! Excluded: a NULL or dead source and another thread's filter-list edit,
//! outside the original's contract. Mutants show the probe catches each
//! broken step.
use core::ffi::{CStr, c_char, c_int, c_longlong, c_void};
use obs_core::ffi::source_save::save_source_bridge;
use proptest::prelude::*;

const POOL: usize = 6;

const ENABLED: u32 = 0x001;
const MUTED: u32 = 0x002;
const PTM: u32 = 0x004;
const PTT: u32 = 0x008;
const MONITORING: u32 = 0x010;
const TRANSITION: u32 = 0x020;
const DYING: u32 = 0x040;
const CANVAS: u32 = 0x080;
const HOTKEYS: u32 = 0x100;
const EDIT: u32 = 0x200;
const NULL_HOTKEY_DATA: u32 = 0x400;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct SourceCase {
    volume: f32,
    balance: f32,
    mixers: u32,
    flags: u32,
    sync: i64,
    ptm_delay: u64,
    ptt_delay: u64,
    di_mode: i32,
    di_order: i32,
    bits: u32,
    filter_count: u8,
    filters: [u8; POOL],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    sources: [SourceCase; POOL],
    root: u8,
}

type Save = unsafe extern "C" fn(source: *mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_source_save_probe(candidate: Save, case: *const Case) -> u32;
    fn oracle_source_save_trace(
        candidate: Option<Save>,
        case: *const Case,
        trace: *mut c_char,
        size: usize,
    ) -> bool;
    fn oracle_source_save_adapters() -> bool;
}

unsafe extern "C" fn shim(source: *mut c_void) -> *mut c_void {
    // SAFETY: a fixture source, on this thread's fixture.
    unsafe { save_source_bridge(source) }
}

fn probe_with(candidate: Save, case: &Case) -> u32 {
    // SAFETY: the case outlives the call; the oracle arms and frees its own
    // fixture.
    unsafe { oracle_source_save_probe(candidate, case) }
}

fn probe(case: &Case) -> u32 {
    probe_with(shim, case)
}

fn trace_of(candidate: Option<Save>, case: &Case) -> String {
    let mut trace = vec![0 as c_char; 32768];
    // SAFETY: the buffer is writable for its size; the oracle writes
    // NUL-terminated text.
    let released =
        unsafe { oracle_source_save_trace(candidate, case, trace.as_mut_ptr(), trace.len()) };
    assert!(released, "the run left a filter mutex held");
    // SAFETY: NUL-terminated by the oracle.
    unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned()
}

/// Runs `body` in a child test process: a `todo!()` or panic inside the
/// extern "C" bridge aborts the process, which would hide every other case.
fn isolated(test: &str, body: impl FnOnce()) {
    const CHILD: &str = "OBS_SOURCE_SAVE_PARITY_CHILD";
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

fn base() -> SourceCase {
    SourceCase {
        volume: 0.75,
        balance: 0.5,
        mixers: 0x3f,
        flags: 2,
        sync: -12,
        ptm_delay: 300,
        ptt_delay: 400,
        di_mode: 4,
        di_order: 1,
        bits: ENABLED,
        ..SourceCase::default()
    }
}

fn case_with(root: SourceCase) -> Case {
    let mut case = Case {
        sources: [base(); POOL],
        root: 0,
    };
    case.sources[0] = root;
    case
}

fn with_filters(mut case: Case, at: usize, filters: &[u8]) -> Case {
    case.sources[at].filter_count = u8::try_from(filters.len()).unwrap();
    case.sources[at].filters[..filters.len()].copy_from_slice(filters);
    case
}

#[test]
fn real_adapters_read_and_write_the_real_fields() {
    // SAFETY: the oracle arms and frees its own fixture.
    assert!(unsafe { oracle_source_save_adapters() });
}

#[test]
fn original_c_is_the_characterized_save() {
    let trace = trace_of(None, &case_with(base()));
    assert_eq!(
        trace,
        "A1;D2;gs0;gv0;gb0;gm0;gy0;gf0;gn0;gu0;ge0;gM0;gp0;gP0;gt0;gT0;go0;gd0;gD0;gc0;S0;H0;\
         si2,prev_ver=LIBOBS;ss2,name=src-a;ss2,uuid=uuid-a;ss2,id=kind;\
         ss2,versioned_id=kind_v2;so2,settings=200;si2,mixers=63;si2,sync=-12;si2,flags=2;\
         sd2,volume=4604930618986332160;sd2,balance=4602678819172646912;sb2,enabled=1;\
         sb2,muted=0;sb2,push-to-mute=0;si2,push-to-mute-delay=300;sb2,push-to-talk=0;\
         si2,push-to-talk-delay=400;so2,hotkeys=206;si2,deinterlace_mode=4;\
         si2,deinterlace_field_order=1;si2,monitoring_type=0;sb2,monitoring_enabled=0;\
         so2,private_settings=212;L0;U0;r200;a1;=2|h206"
            .replace("LIBOBS", &obs_core::version::LIBOBS_API_VER.to_string())
    );
}

fn branch_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for bits in [
        ENABLED,
        0,
        MUTED | PTM | PTT | MONITORING,
        CANVAS,
        HOTKEYS,
        HOTKEYS | NULL_HOTKEY_DATA,
        TRANSITION,
        EDIT,
        EDIT | TRANSITION | HOTKEYS | CANVAS,
        !DYING,
    ] {
        let mut root = base();
        root.bits = bits;
        cases.push(case_with(root));
    }
    // A NULL uuid (pool entry 2) and a NULL canvas uuid (entry 1's canvas)
    // and a NULL unversioned id (entry 4), each as the root.
    for root in [1u8, 2, 4] {
        let mut case = case_with(base());
        case.sources[usize::from(root)].bits = CANVAS | ENABLED;
        case.root = root;
        cases.push(case);
    }
    cases
}

fn edge_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for (volume, balance) in [
        (0.0f32, -0.0f32),
        (f32::MIN_POSITIVE, f32::MAX),
        (f32::INFINITY, f32::NEG_INFINITY),
        (1.0e-45, -1.0),
    ] {
        let mut root = base();
        root.volume = volume;
        root.balance = balance;
        cases.push(case_with(root));
    }
    let mut root = base();
    root.mixers = u32::MAX;
    root.flags = u32::MAX;
    root.sync = i64::MIN;
    root.ptm_delay = u64::MAX;
    root.ptt_delay = 1 << 63;
    root.di_mode = -1;
    root.di_order = i32::MIN;
    root.bits = PTM | PTT;
    cases.push(case_with(root));
    cases
}

fn filter_cases() -> Vec<Case> {
    let plain = case_with(base());
    let mut cases = vec![
        with_filters(plain, 0, &[1]),
        with_filters(plain, 0, &[1, 2, 3]),
        with_filters(plain, 0, &[5, 4, 3, 2, 1]),
    ];
    let mut dying = with_filters(plain, 0, &[1, 2, 3]);
    dying.sources[2].bits |= DYING;
    cases.push(dying);
    let mut all_dying = with_filters(plain, 0, &[1, 2]);
    all_dying.sources[1].bits |= DYING;
    all_dying.sources[2].bits |= DYING;
    cases.push(all_dying);
    let nested = with_filters(with_filters(plain, 0, &[1, 2]), 1, &[3, 4]);
    cases.push(nested);
    let mut nested_edit = with_filters(with_filters(nested, 2, &[5]), 0, &[1, 2]);
    nested_edit.sources[1].bits |= EDIT | HOTKEYS | CANVAS;
    nested_edit.sources[5].bits |= TRANSITION;
    cases.push(nested_edit);
    // The same filter listed twice.
    cases.push(with_filters(plain, 0, &[1, 1]));
    cases
}

#[test]
fn every_branch_and_edge_matches_original_c() {
    isolated("every_branch_and_edge_matches_original_c", || {
        for case in branch_cases()
            .into_iter()
            .chain(edge_cases())
            .chain(filter_cases())
        {
            assert_eq!(probe(&case), 0, "{case:?}");
        }
    });
}

#[test]
fn the_shim_trace_is_the_original_trace() {
    isolated("the_shim_trace_is_the_original_trace", || {
        for case in filter_cases() {
            assert_eq!(trace_of(Some(shim), &case), trace_of(None, &case));
        }
    });
}

// Mutants: the save written by hand over the adapters, each broken in one
// step.
unsafe extern "C" {
    fn obs_source_save_array_create() -> *mut c_void;
    fn obs_source_save_data_create() -> *mut c_void;
    fn obs_source_save_settings(source: *mut c_void) -> *mut c_void;
    fn obs_source_save_hotkey_data(source: *const c_void) -> *mut c_void;
    fn obs_source_save_volume(source: *const c_void) -> f32;
    fn obs_source_save_balance(source: *const c_void) -> f32;
    fn obs_source_save_mixers(source: *const c_void) -> u32;
    fn obs_source_save_sync(source: *const c_void) -> i64;
    fn obs_source_save_flags(source: *const c_void) -> u32;
    fn obs_source_save_name(source: *const c_void) -> *const c_char;
    fn obs_source_save_uuid(source: *const c_void) -> *const c_char;
    fn obs_source_save_unversioned_id(source: *const c_void) -> *const c_char;
    fn obs_source_save_versioned_id(source: *const c_void) -> *const c_char;
    fn obs_source_save_enabled(source: *const c_void) -> bool;
    fn obs_source_save_muted(source: *const c_void) -> bool;
    fn obs_source_save_push_to_mute(source: *mut c_void) -> bool;
    fn obs_source_save_push_to_mute_delay(source: *mut c_void) -> u64;
    fn obs_source_save_push_to_talk(source: *mut c_void) -> bool;
    fn obs_source_save_push_to_talk_delay(source: *mut c_void) -> u64;
    fn obs_source_save_monitoring(source: *const c_void) -> bool;
    fn obs_source_save_deinterlace_mode(source: *const c_void) -> c_int;
    fn obs_source_save_deinterlace_field_order(source: *const c_void) -> c_int;
    fn obs_source_save_canvas(source: *const c_void) -> *mut c_void;
    fn obs_source_save_source_save(source: *mut c_void);
    fn obs_source_save_hotkeys(source: *mut c_void) -> *mut c_void;
    fn obs_source_save_swap_hotkey_data(source: *mut c_void, data: *mut c_void) -> *mut c_void;
    fn obs_source_save_data_release(data: *mut c_void);
    fn obs_source_save_set_int(data: *mut c_void, name: *const c_char, value: c_longlong);
    fn obs_source_save_set_string(data: *mut c_void, name: *const c_char, value: *const c_char);
    fn obs_source_save_set_obj(data: *mut c_void, name: *const c_char, obj: *mut c_void);
    fn obs_source_save_set_double(data: *mut c_void, name: *const c_char, value: f64);
    fn obs_source_save_set_bool(data: *mut c_void, name: *const c_char, value: bool);
    fn obs_source_save_set_array(data: *mut c_void, name: *const c_char, array: *mut c_void);
    fn obs_source_save_canvas_uuid(canvas: *const c_void) -> *const c_char;
    fn obs_source_save_canvas_release(canvas: *mut c_void);
    fn obs_source_save_private_settings(source: *const c_void) -> *mut c_void;
    fn obs_source_save_is_transition(source: *const c_void) -> bool;
    fn obs_source_save_transition_save(source: *mut c_void, data: *mut c_void);
    fn obs_source_save_filter_lock(source: *mut c_void);
    fn obs_source_save_filter_unlock(source: *mut c_void);
    fn obs_source_save_filter_count(source: *const c_void) -> usize;
    fn obs_source_save_filter_at(source: *const c_void, index: usize) -> *mut c_void;
    fn obs_source_save_get_ref(source: *mut c_void) -> *mut c_void;
    fn obs_source_save_release(source: *mut c_void);
    fn obs_source_save_array_push(array: *mut c_void, data: *mut c_void);
    fn obs_source_save_array_release(array: *mut c_void);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mutant {
    /// The hotkey data read after the save callbacks.
    HotkeyDataLate,
    /// The new hotkey data released instead of the old.
    ReleasesNewHotkeys,
    /// The hotkey data read before the callbacks released, not the one the
    /// swap replaced (the original's choice before #8421).
    ReleasesReadHotkeys,
    /// The ids read after the save callback.
    IdsLate,
    /// Private settings read before the save callback.
    PrivateEarly,
    /// Filters saved in list order.
    FiltersForward,
    /// Filter saves made under the filter mutex.
    SavesUnderLock,
    /// The `filters` key set with no kept filter.
    AlwaysSetsFilters,
    /// The canvas reference kept.
    KeepsCanvas,
    /// Monitoring saved as monitor-only.
    MonitorOnly,
    /// The transition check before the private settings.
    TransitionEarly,
}

fn set_int(data: *mut c_void, key: &CStr, value: i64) {
    // SAFETY: the fixture's recorder.
    unsafe { obs_source_save_set_int(data, key.as_ptr(), value) }
}

/// The save, broken as `mutant` says.
///
/// # Safety
/// The fixture's adapters, on this thread's fixture.
#[allow(clippy::too_many_lines)] // One straight copy of the original, step by step.
unsafe fn save(mutant: Mutant, source: *mut c_void) -> *mut c_void {
    use Mutant as M;
    // SAFETY: as the shim, on the fixture.
    unsafe {
        let filters = obs_source_save_array_create();
        let data = obs_source_save_data_create();
        let settings = obs_source_save_settings(source);
        let mut hotkey_data = if mutant == M::HotkeyDataLate {
            core::ptr::null_mut()
        } else {
            obs_source_save_hotkey_data(source)
        };
        let volume = obs_source_save_volume(source);
        let balance = obs_source_save_balance(source);
        let mixers = obs_source_save_mixers(source);
        let sync = obs_source_save_sync(source);
        let flags = obs_source_save_flags(source);
        let name = obs_source_save_name(source);
        let uuid = obs_source_save_uuid(source);
        let early_ids = (mutant != M::IdsLate).then(|| {
            (
                obs_source_save_unversioned_id(source),
                obs_source_save_versioned_id(source),
            )
        });
        let enabled = obs_source_save_enabled(source);
        let muted = obs_source_save_muted(source);
        let ptm = obs_source_save_push_to_mute(source);
        let ptm_delay = obs_source_save_push_to_mute_delay(source);
        let ptt = obs_source_save_push_to_talk(source);
        let ptt_delay = obs_source_save_push_to_talk_delay(source);
        let monitoring = obs_source_save_monitoring(source);
        let di_mode = obs_source_save_deinterlace_mode(source);
        let di_order = obs_source_save_deinterlace_field_order(source);
        let canvas = obs_source_save_canvas(source);
        let early_private =
            (mutant == M::PrivateEarly).then(|| obs_source_save_private_settings(source));
        obs_source_save_source_save(source);
        if mutant == M::HotkeyDataLate {
            hotkey_data = obs_source_save_hotkey_data(source);
        }
        let (id, v_id) = early_ids.unwrap_or_else(|| {
            (
                obs_source_save_unversioned_id(source),
                obs_source_save_versioned_id(source),
            )
        });
        let hotkeys = obs_source_save_hotkeys(source);
        if !hotkeys.is_null() {
            let old = obs_source_save_swap_hotkey_data(source, hotkeys);
            obs_source_save_data_release(match mutant {
                M::ReleasesNewHotkeys => hotkeys,
                M::ReleasesReadHotkeys => hotkey_data,
                _ => old,
            });
            hotkey_data = hotkeys;
        }
        set_int(
            data,
            c"prev_ver",
            i64::from(obs_core::version::LIBOBS_API_VER),
        );
        obs_source_save_set_string(data, c"name".as_ptr(), name);
        obs_source_save_set_string(data, c"uuid".as_ptr(), uuid);
        obs_source_save_set_string(data, c"id".as_ptr(), id);
        obs_source_save_set_string(data, c"versioned_id".as_ptr(), v_id);
        obs_source_save_set_obj(data, c"settings".as_ptr(), settings);
        set_int(data, c"mixers", i64::from(mixers));
        set_int(data, c"sync", sync);
        set_int(data, c"flags", i64::from(flags));
        obs_source_save_set_double(data, c"volume".as_ptr(), f64::from(volume));
        obs_source_save_set_double(data, c"balance".as_ptr(), f64::from(balance));
        obs_source_save_set_bool(data, c"enabled".as_ptr(), enabled);
        obs_source_save_set_bool(data, c"muted".as_ptr(), muted);
        obs_source_save_set_bool(data, c"push-to-mute".as_ptr(), ptm);
        set_int(data, c"push-to-mute-delay", ptm_delay.cast_signed());
        obs_source_save_set_bool(data, c"push-to-talk".as_ptr(), ptt);
        set_int(data, c"push-to-talk-delay", ptt_delay.cast_signed());
        obs_source_save_set_obj(data, c"hotkeys".as_ptr(), hotkey_data);
        set_int(data, c"deinterlace_mode", i64::from(di_mode));
        set_int(data, c"deinterlace_field_order", i64::from(di_order));
        let monitor = if mutant == M::MonitorOnly { 1 } else { 2 };
        set_int(
            data,
            c"monitoring_type",
            if monitoring { monitor } else { 0 },
        );
        obs_source_save_set_bool(data, c"monitoring_enabled".as_ptr(), monitoring);
        if !canvas.is_null() {
            let canvas_uuid = obs_source_save_canvas_uuid(canvas);
            obs_source_save_set_string(data, c"canvas_uuid".as_ptr(), canvas_uuid);
            if mutant != M::KeepsCanvas {
                obs_source_save_canvas_release(canvas);
            }
        }
        let transition_early =
            mutant == M::TransitionEarly && obs_source_save_is_transition(source);
        if transition_early {
            obs_source_save_transition_save(source, data);
        }
        let private_settings =
            early_private.unwrap_or_else(|| obs_source_save_private_settings(source));
        obs_source_save_set_obj(data, c"private_settings".as_ptr(), private_settings);
        if mutant != M::TransitionEarly && obs_source_save_is_transition(source) {
            obs_source_save_transition_save(source, data);
        }
        obs_source_save_filter_lock(source);
        let mut copy = Vec::new();
        let mut i = 0;
        while i < obs_source_save_filter_count(source) {
            let filter = obs_source_save_get_ref(obs_source_save_filter_at(source, i));
            if !filter.is_null() {
                copy.push(filter);
            }
            i += 1;
        }
        let under_lock = mutant == M::SavesUnderLock;
        if !under_lock {
            obs_source_save_filter_unlock(source);
        }
        if mutant == M::FiltersForward {
            copy.reverse();
        }
        if !copy.is_empty() || mutant == M::AlwaysSetsFilters {
            for filter in copy.iter().rev().copied() {
                let filter_data = save(mutant, filter);
                obs_source_save_array_push(filters, filter_data);
                obs_source_save_data_release(filter_data);
                obs_source_save_release(filter);
            }
            obs_source_save_set_array(data, c"filters".as_ptr(), filters);
        }
        if under_lock {
            obs_source_save_filter_unlock(source);
        }
        obs_source_save_data_release(settings);
        obs_source_save_array_release(filters);
        data
    }
}

macro_rules! mutant_fns {
    ($($name:ident => $mutant:expr),* $(,)?) => {
        $(
            unsafe extern "C" fn $name(source: *mut c_void) -> *mut c_void {
                // SAFETY: on the fixture.
                unsafe { save($mutant, source) }
            }
        )*
    };
}

mutant_fns! {
    hotkey_data_late => Mutant::HotkeyDataLate,
    releases_new_hotkeys => Mutant::ReleasesNewHotkeys,
    releases_read_hotkeys => Mutant::ReleasesReadHotkeys,
    ids_late => Mutant::IdsLate,
    private_early => Mutant::PrivateEarly,
    filters_forward => Mutant::FiltersForward,
    saves_under_lock => Mutant::SavesUnderLock,
    always_sets_filters => Mutant::AlwaysSetsFilters,
    keeps_canvas => Mutant::KeepsCanvas,
    monitor_only => Mutant::MonitorOnly,
    transition_early => Mutant::TransitionEarly,
}

#[test]
fn mutants_are_caught() {
    isolated("mutants_are_caught", || {
        let cases: Vec<Case> = branch_cases()
            .into_iter()
            .chain(edge_cases())
            .chain(filter_cases())
            .collect();
        for (name, mutant) in [
            ("hotkey_data_late", hotkey_data_late as Save),
            ("releases_new_hotkeys", releases_new_hotkeys),
            ("releases_read_hotkeys", releases_read_hotkeys),
            ("ids_late", ids_late),
            ("private_early", private_early),
            ("filters_forward", filters_forward),
            ("saves_under_lock", saves_under_lock),
            ("always_sets_filters", always_sets_filters),
            ("keeps_canvas", keeps_canvas),
            ("monitor_only", monitor_only),
            ("transition_early", transition_early),
        ] {
            assert!(
                cases.iter().any(|case| probe_with(mutant, case) != 0),
                "mutant {name} survived"
            );
        }
        for case in &cases {
            assert_eq!(probe(case), 0);
        }
    });
}

/// Any float with every NaN made the quiet default one: a 32-bit x86 float
/// return may quiet a signaling NaN in either language.
fn quiet_f32() -> impl Strategy<Value = f32> {
    any::<f32>().prop_map(|v| if v.is_nan() { f32::NAN } else { v })
}

fn source_strategy() -> impl Strategy<Value = SourceCase> {
    (
        (quiet_f32(), quiet_f32(), any::<u32>(), any::<u32>()),
        (any::<i64>(), any::<u64>(), any::<u64>()),
        (any::<i32>(), any::<i32>(), 0..0x800_u32),
    )
        .prop_map(
            |(
                (volume, balance, mixers, flags),
                (sync, ptm_delay, ptt_delay),
                (di_mode, di_order, bits),
            )| SourceCase {
                volume,
                balance,
                mixers,
                flags,
                sync,
                ptm_delay,
                ptt_delay,
                di_mode,
                di_order,
                bits,
                filter_count: 0,
                filters: [0; POOL],
            },
        )
}

#[test]
fn any_source_tree_matches_original_c() {
    isolated("any_source_tree_matches_original_c", || {
        let config = ProptestConfig {
            cases: obs_c_oracle::parity::cases(256),
            failure_persistence: None,
            ..ProptestConfig::default()
        };
        // Filters only of later pool entries, so every tree is finite.
        let strategy = (
            proptest::collection::vec(source_strategy(), POOL),
            proptest::collection::vec(proptest::collection::vec(0..POOL as u8, 0..=3), POOL),
        );
        proptest::test_runner::TestRunner::new(config)
            .run(&strategy, |(sources, lists)| {
                let mut case = Case::default();
                for (at, (source, list)) in sources.iter().zip(&lists).enumerate() {
                    case.sources[at] = *source;
                    // The root is never dying: the C test's sources are live.
                    let later: Vec<u8> = list
                        .iter()
                        .copied()
                        .filter(|&f| usize::from(f) > at)
                        .collect();
                    case = with_filters(case, at, &later);
                }
                case.sources[0].bits &= !DYING;
                prop_assert_eq!(probe(&case), 0, "{:?}", case);
                Ok(())
            })
            .unwrap();
    });
}
