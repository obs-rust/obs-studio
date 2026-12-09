//! Tier 3: `load_all_callback` against the original C (#6379), on the
//! recording fixture of `oracle/module_load_callback.c`.
//!
//! Every module type (and one past the last), every code `obs_open_module`
//! returns (the C reads an unset module for any other), both init results,
//! with and without fail info, plugin or not, core name or not, already
//! loaded or not, and safe and disabled lists that are empty, name the module
//! or name others; plus 512 random cases. The trace (every host call with
//! whether it got the info's own paths and the fixture's modules, and every
//! log line), the fail info's list and count, how many disabled modules were
//! made and each module's final type must match.

use core::ffi::{CStr, c_char, c_int, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_load_callback::{Blog, Calls, load_all_callback_with};
use proptest::prelude::*;

const NAME_MAX: usize = 16;
const STR_MAX: usize = 64;
const LIST_MAX: usize = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Case {
    module_type: u32,
    code: i32,
    plugin: u8,
    core_name: u8,
    loaded: u8,
    init: u8,
    has_fail_info: u8,
    safe_count: u8,
    disabled_count: u8,
    _pad: u8,
    name: [c_char; NAME_MAX],
    bin_path: [c_char; STR_MAX],
    data_path: [c_char; STR_MAX],
    safe: [[c_char; NAME_MAX]; LIST_MAX],
    disabled: [[c_char; NAME_MAX]; LIST_MAX],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Outcome {
    fail_count: u32,
    disabled_made: u32,
    opened_type: u32,
    disabled_type: [u32; 2],
    fail_modules: [c_char; 128],
    trace: [c_char; 1024],
}

#[derive(Debug, PartialEq, Eq)]
struct Report {
    fail_count: u32,
    disabled_made: u32,
    opened_type: u32,
    disabled_type: [u32; 2],
    fail_modules: String,
    trace: String,
}

type CallbackFn = unsafe extern "C" fn(*mut c_void, *const c_void);

unsafe extern "C" {
    fn oracle_module_load_callback_run(
        candidate: Option<CallbackFn>,
        case: *const Case,
        out: *mut Outcome,
    ) -> bool;
    fn oracle_module_load_callback_blog(level: c_int, format: *const c_char, ...);
}

enum Recorder {}

impl Calls for Recorder {
    fn blog() -> Blog {
        oracle_module_load_callback_blog
    }
}

unsafe extern "C" fn rust_callback(param: *mut c_void, info: *const c_void) {
    // SAFETY: the fixture's fail info and module info, as it hands them to
    // the C.
    unsafe { load_all_callback_with::<Recorder>(param, info) }
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn text<const N: usize>(value: &str) -> [c_char; N] {
    let mut out = [0; N];
    for (slot, byte) in out.iter_mut().zip(value.bytes().take(N - 1)) {
        *slot = byte as c_char;
    }
    out
}

fn string(raw: &[c_char]) -> String {
    // SAFETY: the fixture NUL-terminates every string it reports.
    unsafe { CStr::from_ptr(raw.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn case(name: &str) -> Case {
    Case {
        module_type: 2,
        code: 0,
        plugin: 1,
        core_name: 0,
        loaded: 0,
        init: 1,
        has_fail_info: 1,
        safe_count: 0,
        disabled_count: 0,
        _pad: 0,
        name: text(name),
        bin_path: text(&format!("obs-plugins/64bit/{name}.so")),
        data_path: text(&format!("data/obs-plugins/{name}")),
        safe: [text(""); LIST_MAX],
        disabled: [text(""); LIST_MAX],
    }
}

fn run(candidate: Option<CallbackFn>, case: &Case) -> Report {
    // SAFETY: an all-zero outcome is valid; the fixture overwrites it.
    let mut out: Outcome = unsafe { core::mem::zeroed() };
    // SAFETY: the case and outcome are live for the call.
    assert!(unsafe { oracle_module_load_callback_run(candidate, case, &raw mut out) });
    Report {
        fail_count: out.fail_count,
        disabled_made: out.disabled_made,
        opened_type: out.opened_type,
        disabled_type: out.disabled_type,
        fail_modules: string(&out.fail_modules),
        trace: string(&out.trace),
    }
}

fn check(case: &Case) -> Report {
    let _guard = lock();
    let want = run(None, case);
    let got = run(Some(rust_callback), case);
    assert_eq!(got, want, "{case:?}");
    want
}

/// The lists a case can have: empty, naming the module (among others or
/// alone), or naming only others.
fn lists(name: &str) -> [(u8, [[c_char; NAME_MAX]; LIST_MAX]); 4] {
    [
        (0, [text(""); LIST_MAX]),
        (1, [text(name), text(""), text("")]),
        (3, [text("alpha"), text("beta"), text(name)]),
        (2, [text("alpha"), text("beta"), text("")]),
    ]
}

#[test]
fn every_ladder_and_route_matches_the_c() {
    let codes = [0, -1, -2, -3, -4, -5];
    let mut runs = 0;
    for module_type in 0..5 {
        for code in codes {
            for flags in 0u8..32 {
                for (safe_count, safe) in lists("mod") {
                    for (disabled_count, disabled) in lists("mod") {
                        let mut c = case("mod");
                        c.module_type = module_type;
                        c.code = code;
                        c.plugin = flags & 1;
                        c.core_name = (flags >> 1) & 1;
                        c.loaded = (flags >> 2) & 1;
                        c.init = (flags >> 3) & 1;
                        c.has_fail_info = (flags >> 4) & 1;
                        c.safe_count = safe_count;
                        c.safe = safe;
                        c.disabled_count = disabled_count;
                        c.disabled = disabled;
                        check(&c);
                        runs += 1;
                    }
                }
            }
        }
    }
    assert_eq!(runs, 5 * 6 * 32 * 16);
}

#[test]
fn a_plugin_that_loads_logs_nothing_and_takes_its_type() {
    let report = check(&case("obs-ffmpeg"));
    assert_eq!(report.opened_type, 2);
    assert_eq!(report.trace, "P=G=O==Io");
}

#[test]
fn a_failure_is_appended_to_the_fail_info() {
    let mut c = case("obs-x264");
    c.code = -2;
    let report = check(&c);
    assert_eq!(report.fail_count, 2);
    assert_eq!(report.fail_modules, "before;obs-x264;");
    assert_eq!(report.disabled_made, 1);
}

#[test]
fn an_already_loaded_plugin_names_the_loaded_path() {
    let mut c = case("obs-qsv11");
    c.loaded = 1;
    let report = check(&c);
    assert!(report.trace.ends_with(
        "[2Skipping plugin 'obs-qsv11' at 'obs-plugins/64bit/obs-qsv11.so', already loaded from 'loaded/obs-qsv11.so']"
    ));
}

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("mod".to_owned()),
        Just("alpha".to_owned()),
        Just(String::new()),
        "[a-z-]{1,15}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn random_cases_match_the_c(
        module_type in 0u32..6,
        code in -5i32..=0,
        flags in 0u8..32,
        name in name_strategy(),
        safe in proptest::collection::vec(name_strategy(), 0..=LIST_MAX),
        disabled in proptest::collection::vec(name_strategy(), 0..=LIST_MAX),
    ) {
        let mut c = case(&name);
        c.module_type = module_type;
        c.code = code;
        c.plugin = flags & 1;
        c.core_name = (flags >> 1) & 1;
        c.loaded = (flags >> 2) & 1;
        c.init = (flags >> 3) & 1;
        c.has_fail_info = (flags >> 4) & 1;
        c.safe_count = safe.len() as u8;
        for (slot, entry) in c.safe.iter_mut().zip(&safe) {
            *slot = text(entry);
        }
        c.disabled_count = disabled.len() as u8;
        for (slot, entry) in c.disabled.iter_mut().zip(&disabled) {
            *slot = text(entry);
        }
        check(&c);
    }
}
