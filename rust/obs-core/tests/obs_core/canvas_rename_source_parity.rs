//! Tier 3: the original `obs_canvas_rename_source` (#6593; renamed
//! `oracle_*`) vs the Rust bridge over the production adapters, on real
//! `struct obs_source` / `struct obs_canvas` layouts. The weak-canvas lookup,
//! the release and signal delivery are recording stand-ins shared by both, so
//! the traces hold every call, its arguments and each signal's payload in order.
//! The Rust renames in the canvas's real list (#7702), so the line of the
//! original's name-table stand-in is checked and left out.
//!
//! Two intentional differences. The source keeps its place in the list (#7702),
//! which [`run`] checks here. And a source that another thread took out of the
//! canvas after the lookup is not renamed (#7742): here it is always listed; Tier
//! 1 and `test/cmocka/test_canvas_lifetimes.c` cover the other case.
use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};

use obs_core::ffi::canvas_rename_source::rename_source_bridge;
use proptest::prelude::*;

use super::source_registry_ops;

unsafe extern "C" {
    fn oracle_obs_canvas_rename_source(source: *mut c_void, name: *const c_char);
    fn oracle_crs_new(
        old_name: *const c_char,
        taken: *const c_char,
        flags: u32,
        has_canvas: bool,
        mutate: u32,
    ) -> *mut c_void;
    fn oracle_crs_select(fixture: *mut c_void);
    fn oracle_crs_source(fixture: *mut c_void) -> *mut c_void;
    fn oracle_crs_other(fixture: *mut c_void) -> *mut c_void;
    fn oracle_crs_canvas(fixture: *mut c_void) -> *mut c_void;
    fn oracle_canvas_sources_end(canvas: *mut c_void);
    fn oracle_crs_trace(fixture: *mut c_void) -> *const c_char;
    fn oracle_crs_free(fixture: *mut c_void);
}

const MAIN: u32 = 1;
const PROGRAM: u32 = 2 | 4 | 8;
const MUTATE_PAYLOAD: u32 = 1;
const MUTATE_FLAGS: u32 = 2;
const MUTATE_NAME: u32 = 4;

#[derive(Clone, Debug)]
struct Case {
    old: Option<Vec<u8>>,
    requested: Vec<u8>,
    taken: Option<Vec<u8>>,
    flags: u32,
    has_canvas: bool,
    mutate: u32,
}

fn opt(value: Option<&CString>) -> *const c_char {
    value.map_or(core::ptr::null(), |v| v.as_ptr())
}

fn run(rust: bool, case: &Case) -> String {
    let old = case.old.clone().map(|n| CString::new(n).unwrap());
    let taken = case.taken.clone().map(|n| CString::new(n).unwrap());
    let requested = CString::new(case.requested.clone()).unwrap();
    // SAFETY: the fixture owns real C layouts, copies its names and lives
    // until freed; the stand-ins it selects are thread-local.
    unsafe {
        let fixture = oracle_crs_new(
            opt(old.as_ref()),
            opt(taken.as_ref()),
            case.flags,
            case.has_canvas,
            case.mutate,
        );
        assert!(!fixture.is_null());
        oracle_crs_select(fixture);
        let source = oracle_crs_source(fixture);
        if rust {
            let (canvas, other) = (oracle_crs_canvas(fixture), oracle_crs_other(fixture));
            let mut listed = Vec::new();
            if case.has_canvas {
                listed.push(source);
                if case.taken.is_some() {
                    listed.push(other);
                }
            }
            source_registry_ops::install();
            for source in &listed {
                source_registry_ops::canvas_insert(canvas, *source);
            }
            rename_source_bridge(source, requested.as_ptr());
            assert_eq!(source_registry_ops::canvas_sources(canvas), listed);
            oracle_canvas_sources_end(canvas);
        } else {
            oracle_obs_canvas_rename_source(source, requested.as_ptr());
        }
        let trace = CStr::from_ptr(oracle_crs_trace(fixture))
            .to_string_lossy()
            .into_owned();
        oracle_crs_free(fixture);
        trace
    }
}

fn compare(case: &Case) -> String {
    let c = run(false, case);
    let rust = run(true, case);
    let table = format!(
        "setname_ht ctx=ok head=ok name={}\n",
        String::from_utf8_lossy(&case.requested)
    );
    assert_eq!(c.contains(&table), case.has_canvas);
    assert_eq!(rust, c.replacen(&table, "", 1), "{case:?}");
    c
}

fn case(old: &[u8], requested: &[u8], flags: u32) -> Case {
    Case {
        old: Some(old.to_vec()),
        requested: requested.to_vec(),
        taken: None,
        flags,
        has_canvas: true,
        mutate: 0,
    }
}

#[test]
fn main_canvas_rename_matches_the_original() {
    let trace = compare(&case(b"scene", b"scene 2", MAIN | PROGRAM));
    assert_eq!(
        trace,
        "get_canvas weak=ok -> canvas\n\
         setname_ht ctx=ok head=ok name=scene 2\n\
         signal source rename source=ok new=scene 2 prev=scene\n\
         signal canvas source_rename source=ok new=scene 2 prev=scene\n\
         signal core source_rename source=ok new=scene 2 prev=scene\n\
         release ok\n\
         name=scene 2 flags=15\n"
    );
}

#[test]
fn other_canvas_and_no_canvas_match_the_original() {
    let other = compare(&case(b"a", b"b", PROGRAM));
    assert!(!other.contains("signal core"));
    let mut gone = case(b"a", b"b", MAIN);
    gone.has_canvas = false;
    assert_eq!(
        compare(&gone),
        "get_canvas weak=ok -> null\nname=a flags=1\n"
    );
}

#[test]
fn taken_name_null_old_name_and_callbacks_match_the_original() {
    let mut taken = case(b"a", b"b", MAIN);
    taken.taken = Some(b"b".to_vec());
    assert!(compare(&taken).contains("new=b 2 prev=a"));

    let mut unnamed = case(b"", b"b", MAIN);
    unnamed.old = None;
    assert!(compare(&unnamed).contains("prev=(null)"));

    for mutate in 0..8 {
        for flags in [MAIN, PROGRAM, MAIN | PROGRAM] {
            let mut mutated = case(b"a", b"b", flags);
            mutated.mutate = mutate;
            compare(&mutated);
        }
    }
    let mut payload = case(b"a", b"b", MAIN);
    payload.mutate = MUTATE_PAYLOAD | MUTATE_NAME;
    let trace = compare(&payload);
    assert!(trace.contains("signal core source_rename source=ok new=b prev=callback"));
    assert!(trace.ends_with("name=inside flags=1\n"));
    let mut flip = case(b"a", b"b", MAIN);
    flip.mutate = MUTATE_FLAGS;
    assert!(!compare(&flip).contains("signal core"));
}

fn name() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![Just(b'a'), Just(b'b'), Just(b' '), 0x01u8..=0xff],
        0..6,
    )
}

proptest! {
    #[test]
    fn any_rename_matches_the_original(
        old in prop::option::of(name()),
        requested in name(),
        taken in prop::option::of(name().prop_filter("a name", |name| !name.is_empty())),
        flags in any::<u32>(),
        has_canvas in any::<bool>(),
        mutate in 0u32..8,
    ) {
        // Two sources of one canvas have different names.
        prop_assume!(old.is_none() || old != taken);
        compare(&Case { old, requested, taken, flags, has_canvas, mutate });
    }
}
