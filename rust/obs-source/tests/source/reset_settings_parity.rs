//! Tier 3: the unchanged extracted `obs_source_reset_settings()`
//! (`obs-source-reset-settings.c.h`) against the Rust ABI, both over the
//! real private source layout of `source_update.c`'s fixture: a recording
//! update callback, real source and core signal handlers, and an optional
//! nested reset from inside the callback through the same entry. Both sides
//! clear through the same `obs_data_clear()` and update through the same
//! exported `obs_source_update()`, so this compares what reaches them and
//! everything after: the stored and incoming settings, the event order, the
//! callback's count, arguments and the settings it saw, and the defer count.
//! The caller may pass the source's own settings object (aliasing). No
//! intentional differences; no input exclusions.
use core::ffi::{CStr, c_char, c_long, c_void};
use core::ptr;
use obs_source::ffi::source_reset_settings::obs_source_reset_settings as reset;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type Entry = unsafe extern "C" fn(*mut c_void, *mut c_void);
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);
unsafe extern "C" {
    fn obs_data_create() -> *mut c_void;
    fn obs_data_release(data: *mut c_void);
    fn obs_data_get_json(data: *mut c_void) -> *const c_char;
    fn obs_data_set_int(data: *mut c_void, name: *const c_char, value: i64);
    fn obs_data_set_string(data: *mut c_void, name: *const c_char, value: *const c_char);
    fn obs_data_set_bool(data: *mut c_void, name: *const c_char, value: bool);
    fn oracle_obs_source_reset_settings(source: *mut c_void, settings: *mut c_void);
    fn oracle_source_update_new(
        entry: Entry,
        stored: *mut c_void,
        nested: *mut c_void,
        flags: u32,
        bits: u32,
        defer: c_long,
    ) -> *mut c_void;
    fn oracle_source_update_run(fixture: *mut c_void, null_source: bool, incoming: *mut c_void);
    fn oracle_source_update_record(
        fixture: *const c_void,
        updates: *mut u32,
        identity: *mut bool,
        seen: *mut *const c_char,
        defer: *mut c_long,
        stored: *mut c_void,
        bits: u32,
    ) -> *const c_char;
    fn oracle_source_update_free(fixture: *mut c_void);
    fn oracle_source_reset_settings_logs(
        reset: Entry,
        get: GetLog,
        set: SetLog,
        incoming: *mut c_void,
    ) -> bool;
}

const KEYS: [&CStr; 3] = [c"a", c"b", c"c"];

#[derive(Clone, Debug)]
enum Value {
    Int(i64),
    Str(&'static CStr),
    Bool(bool),
}

/// A settings object, or NULL.
type Spec = Option<Vec<(usize, Value)>>;

fn build(spec: &Spec) -> *mut c_void {
    let Some(items) = spec else {
        return ptr::null_mut();
    };
    // SAFETY: each object is created here and every key is a static C string.
    unsafe {
        let data = obs_data_create();
        for (key, value) in items {
            let key = KEYS[key % KEYS.len()].as_ptr();
            match value {
                Value::Int(v) => obs_data_set_int(data, key, *v),
                Value::Str(v) => obs_data_set_string(data, key, v.as_ptr()),
                Value::Bool(v) => obs_data_set_bool(data, key, *v),
            }
        }
        data
    }
}

fn json(data: *mut c_void) -> Option<String> {
    if data.is_null() {
        return None;
    }
    // SAFETY: a live data object; its JSON lives until the next change.
    let text = unsafe { obs_data_get_json(data) };
    // SAFETY: obs_data_get_json() gives NULL or a NUL-terminated string.
    (!text.is_null()).then(|| {
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    })
}

/// The JSON of a fresh object built from `spec`, released after.
fn owned_json(spec: &Spec) -> Option<String> {
    let data = build(spec);
    let text = json(data);
    if !data.is_null() {
        // SAFETY: created by build() above and released once.
        unsafe { obs_data_release(data) };
    }
    text
}

fn empty_json() -> Option<String> {
    owned_json(&Some(vec![]))
}

/// The JSON's content, ignoring key order.
fn parsed(text: &Option<String>) -> Option<serde_json::Value> {
    text.as_deref()
        .map(|text| serde_json::from_str(text).expect("obs_data JSON"))
}

#[derive(Clone, Debug)]
struct Case {
    stored: Spec,
    incoming: Spec,
    /// Pass the source's own settings object instead of `incoming`.
    alias: bool,
    nested: Spec,
    null_source: bool,
    flags: u32,
    bits: u32,
    defer: c_long,
}

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    events: String,
    updates: u32,
    identity: bool,
    seen: Option<String>,
    defer: c_long,
    stored: Option<String>,
    incoming: Option<String>,
}

fn run(entry: Entry, case: &Case) -> Outcome {
    let stored = build(&case.stored);
    let incoming = if case.alias {
        ptr::null_mut()
    } else {
        build(&case.incoming)
    };
    let nested = build(&case.nested);
    let passed = if case.alias { stored } else { incoming };
    // SAFETY: the fixture borrows the three objects, which outlive it; each
    // object created here is released once.
    unsafe {
        let fixture =
            oracle_source_update_new(entry, stored, nested, case.flags, case.bits, case.defer);
        assert!(!fixture.is_null());
        oracle_source_update_run(fixture, case.null_source, passed);
        let (mut updates, mut identity, mut seen, mut defer) = (0, false, ptr::null(), 0);
        let events = oracle_source_update_record(
            fixture,
            &mut updates,
            &mut identity,
            &mut seen,
            &mut defer,
            stored,
            case.bits,
        );
        let outcome = Outcome {
            events: CStr::from_ptr(events).to_string_lossy().into_owned(),
            updates,
            identity,
            seen: (!seen.is_null()).then(|| CStr::from_ptr(seen).to_string_lossy().into_owned()),
            defer,
            stored: json(stored),
            incoming: json(passed),
        };
        oracle_source_update_free(fixture);
        for data in [stored, incoming, nested] {
            if !data.is_null() {
                obs_data_release(data);
            }
        }
        outcome
    }
}

fn check(case: &Case) -> Outcome {
    let rust = run(reset, case);
    let original = run(oracle_obs_source_reset_settings, case);
    assert_eq!(rust, original, "{case:?}");
    assert!(rust.identity, "{case:?}");
    rust
}

fn specs() -> Vec<Spec> {
    vec![
        None,
        Some(vec![]),
        Some(vec![(0, Value::Int(1)), (1, Value::Str(c"stored"))]),
        Some(vec![(1, Value::Int(2)), (2, Value::Bool(true))]),
    ]
}

#[test]
fn characterized_edges() {
    if !crate::output::isolated(concat!(module_path!(), "::characterized_edges")) {
        return;
    }
    for stored in specs() {
        for incoming in specs() {
            for alias in [false, true] {
                for flags in [0, 1, 2, u32::MAX] {
                    for bits in 0..16 {
                        for defer in [-1, 0, 5] {
                            let case = Case {
                                stored: stored.clone(),
                                incoming: incoming.clone(),
                                alias,
                                nested: Some(vec![(2, Value::Int(30))]),
                                null_source: false,
                                flags,
                                bits,
                                defer,
                            };
                            let outcome = check(&case);
                            let video = flags & 1 != 0;
                            let dispatch = !video && bits & 3 == 3;
                            assert_eq!(outcome.defer, if video { defer + 1 } else { defer });
                            assert_eq!(
                                outcome.updates,
                                if dispatch { 1 + ((bits >> 3) & 1) } else { 0 }
                            );
                            // Without a nested reset, a stored object ends
                            // holding exactly the caller's settings (the merge
                            // copies keys in its own order), never anything
                            // from before the clear; an aliased call ends empty.
                            if case.stored.is_some() && !(dispatch && bits & 8 != 0) {
                                let expect = if alias {
                                    empty_json()
                                } else {
                                    outcome.incoming.clone().or(empty_json())
                                };
                                assert_eq!(parsed(&outcome.stored), parsed(&expect), "{case:?}");
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn pinned_orders_match_test_source_reset_settings() {
    if !crate::output::isolated(concat!(
        module_path!(),
        "::pinned_orders_match_test_source_reset_settings"
    )) {
        return;
    }
    let case = |bits, alias, incoming: Spec| Case {
        stored: Some(vec![(0, Value::Int(1))]),
        incoming,
        alias,
        nested: Some(vec![(2, Value::Int(30))]),
        null_source: false,
        flags: 0,
        bits,
        defer: 0,
    };
    let replacement = Some(vec![(1, Value::Int(42))]);
    let outcome = check(&case(0b0011, false, replacement.clone()));
    assert_eq!(outcome.events, "UGL");
    assert_eq!(outcome.stored, outcome.incoming);
    assert_eq!(outcome.seen, outcome.incoming);
    let outcome = check(&case(0b0011, false, None));
    assert_eq!(outcome.events, "UGL");
    assert_eq!(outcome.stored, empty_json());
    let outcome = check(&case(0b0011, true, None));
    assert_eq!(outcome.events, "UGL");
    assert_eq!(outcome.stored, empty_json());
    assert_eq!(
        check(&case(0b0111, false, replacement.clone())).events,
        "UL"
    );
    assert_eq!(check(&case(0b1011, false, replacement)).events, "UUGL)GL");
}

#[test]
fn null_source_matches_c() {
    if !crate::output::isolated(concat!(module_path!(), "::null_source_matches_c")) {
        return;
    }
    for incoming in specs() {
        let outcome = check(&Case {
            stored: Some(vec![(0, Value::Int(1))]),
            incoming,
            alias: false,
            nested: None,
            null_source: true,
            flags: 0,
            bits: 3,
            defer: 0,
        });
        assert_eq!((outcome.events.as_str(), outcome.updates), ("", 0));
        assert_eq!(outcome.stored, owned_json(&Some(vec![(0, Value::Int(1))])));
        let data = build(&Some(vec![(1, Value::Int(2))]));
        let before = json(data);
        // SAFETY: this isolated process owns the log handler; the probe
        // restores it. The incoming object is released once, after.
        unsafe {
            assert!(oracle_source_reset_settings_logs(
                reset,
                base_get_log_handler,
                base_set_log_handler,
                data
            ));
            assert_eq!(json(data), before);
            obs_data_release(data);
        }
    }
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<i64>().prop_map(Value::Int),
        prop_oneof![Just(c""), Just(c"stored"), Just(c"x y")].prop_map(Value::Str),
        any::<bool>().prop_map(Value::Bool),
    ]
}

fn spec() -> impl Strategy<Value = Spec> {
    prop::option::weighted(0.8, prop::collection::vec((0_usize..3, value()), 0..4))
}

#[test]
fn random_resets_match_c() {
    if !crate::output::isolated(concat!(module_path!(), "::random_resets_match_c")) {
        return;
    }
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(
            &(
                (spec(), spec(), spec()),
                (prop::bool::weighted(0.2), prop::bool::weighted(0.1)),
                any::<u32>(),
                0_u32..16,
                -3 as c_long..4,
            ),
            |((stored, incoming, nested), (alias, null_source), flags, bits, defer)| {
                check(&Case {
                    stored,
                    incoming,
                    alias,
                    nested,
                    null_source,
                    flags,
                    bits,
                    defer,
                });
                Ok(())
            },
        )
        .unwrap();
}
