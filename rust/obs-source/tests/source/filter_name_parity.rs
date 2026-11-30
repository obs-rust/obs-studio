//! Tier 3: the original C `get_new_filter_name()` and `filter_compatible()`
//! (with the original decisions of `obs-source-duplicate.c.h` and
//! `obs-source-filter-chain.c.h`) against the Rust exports, on noise-filled
//! real-header sources, with the by-name lookup and the release recorded by
//! the oracle's stand-ins: the log of every call with its destination,
//! candidate and hit, the returned name (or NULL), and every fixture byte.
use core::ffi::{CStr, c_char, c_int, c_long, c_void};
use obs_source::ffi::source_filter_name::{filter_compatible, get_new_filter_name};
use obs_util::ffi::bmem::bmemdup;
use proptest::prelude::*;
use std::ffi::CString;

type NameFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type CompatibleFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;

unsafe extern "C" {
    fn oracle_sfn_name_run(
        name_fn: Option<NameFn>,
        noise: u8,
        null_dst: bool,
        name: *const c_char,
        taken: *const *const c_char,
        taken_count: usize,
        null_taken: bool,
        rename_at: c_long,
        rename_to: *const c_char,
        log: *mut c_char,
        log_size: usize,
        result: *mut c_char,
        result_size: usize,
        null_result: *mut bool,
        unchanged: *mut bool,
    ) -> bool;
    fn oracle_sfn_compatible_run(
        compatible_fn: Option<CompatibleFn>,
        noise: u8,
        source_flags: u32,
        filter_flags: u32,
        same: bool,
        unchanged: *mut bool,
    ) -> c_int;
    fn obs_source_filter_name_lookup(dst: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_filter_name_release(filter: *mut c_void);
    fn obs_source_filter_name_output_flags(source: *const c_void) -> u32;
}

/// The most taken names a case has (`SFN_FILTERS`).
const FILTERS: usize = 8;

#[derive(Clone, Debug)]
struct Case {
    noise: u8,
    null_dst: bool,
    name: Option<Vec<u8>>,
    taken: Vec<Vec<u8>>,
    null_taken: bool,
    /// The lookup (from 0) that rewrites the caller's name, or -1.
    rename_at: c_long,
    rename_to: Vec<u8>,
}

/// What one call left: the log, the name (`None` for NULL) and whether the
/// fixture's bytes are unchanged.
type Outcome = (String, Option<Vec<u8>>, bool);

fn c_string(bytes: &[u8]) -> CString {
    CString::new(bytes).expect("case names have no NUL")
}

/// One call; `None` runs the original C.
fn run(case: &Case, name_fn: Option<NameFn>) -> Outcome {
    let name = case.name.as_deref().map(c_string);
    let taken: Vec<CString> = case.taken.iter().map(|t| c_string(t)).collect();
    let taken_ptrs: Vec<*const c_char> = taken.iter().map(|t| t.as_ptr()).collect();
    let rename_to = c_string(&case.rename_to);
    let mut log = vec![0 as c_char; 4096];
    let mut result = vec![0 as c_char; 256];
    let mut null_result = false;
    let mut unchanged = false;
    // SAFETY: the oracle builds and frees its own fixture, reads the
    // strings given, writes within the sizes given and frees the name.
    let ok = unsafe {
        oracle_sfn_name_run(
            name_fn,
            case.noise,
            case.null_dst,
            name.as_ref().map_or(core::ptr::null(), |n| n.as_ptr()),
            taken_ptrs.as_ptr(),
            taken_ptrs.len(),
            case.null_taken,
            case.rename_at,
            rename_to.as_ptr(),
            log.as_mut_ptr(),
            log.len(),
            result.as_mut_ptr(),
            result.len(),
            &mut null_result,
            &mut unchanged,
        )
    };
    assert!(ok, "the oracle's buffers fit {case:?}");
    // SAFETY: the oracle wrote NUL-terminated strings.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    let result = (!null_result)
        // SAFETY: as above.
        .then(|| {
            unsafe { CStr::from_ptr(result.as_ptr()) }
                .to_bytes()
                .to_vec()
        });
    (log, result, unchanged)
}

fn both(case: &Case) -> (Outcome, Outcome) {
    (run(case, None), run(case, Some(get_new_filter_name)))
}

fn check(case: &Case) -> Outcome {
    let (c, rust) = both(case);
    assert_eq!(c, rust, "{case:?}");
    assert!(c.2, "the fixture is unchanged {case:?}");
    c
}

fn case(name: Option<&str>, taken: &[&str]) -> Case {
    Case {
        noise: 0xa5,
        null_dst: false,
        name: name.map(|n| n.as_bytes().to_vec()),
        taken: taken.iter().map(|t| t.as_bytes().to_vec()).collect(),
        null_taken: false,
        rename_at: -1,
        rename_to: Vec::new(),
    }
}

#[test]
fn a_free_name() {
    let (log, name, _) = check(&case(Some("Color"), &[]));
    assert_eq!(log, "L(D,\"Color\")=N;");
    assert_eq!(name.as_deref(), Some(&b"Color"[..]));
}

#[test]
fn one_and_several_taken_names() {
    let (log, name, _) = check(&case(Some("Color"), &["Color"]));
    assert_eq!(log, "L(D,\"Color\")=0;R(0);L(D,\"Color 2\")=N;");
    assert_eq!(name.as_deref(), Some(&b"Color 2"[..]));
    let (log, name, _) = check(&case(Some("Color"), &["Color 3", "Color", "Color 2"]));
    assert_eq!(
        log,
        "L(D,\"Color\")=1;R(1);L(D,\"Color 2\")=2;R(2);L(D,\"Color 3\")=0;R(0);L(D,\"Color 4\")=N;"
    );
    assert_eq!(name.as_deref(), Some(&b"Color 4"[..]));
}

#[test]
fn a_name_ending_in_a_number() {
    let (_, name, _) = check(&case(Some("Color 2"), &["Color 2", "Color 2 2"]));
    assert_eq!(name.as_deref(), Some(&b"Color 2 3"[..]));
}

#[test]
fn null_and_empty_names() {
    for name in [None, Some("")] {
        let (log, out, _) = check(&case(name, &[]));
        assert_eq!(log, "L(D,NULL)=N;");
        assert_eq!(out, None);
        let mut hit = case(name, &[]);
        hit.null_taken = true;
        let (log, out, _) = check(&hit);
        assert_eq!(log.split(';').next(), Some("L(D,NULL)=7"));
        let want: &[u8] = if name.is_some() { b" 2" } else { b"(null) 2" };
        assert_eq!(out.as_deref(), Some(want));
    }
}

#[test]
fn a_null_destination_is_passed_on() {
    let mut c = case(Some("a"), &["a"]);
    c.null_dst = true;
    let (log, _, _) = check(&c);
    assert!(log.starts_with("L(N,\"a\")=0;"), "{log}");
}

#[test]
fn the_name_is_read_again_for_each_retry() {
    let mut c = case(Some("a"), &["a"]);
    c.rename_at = 0;
    c.rename_to = b"b".to_vec();
    let (log, name, _) = check(&c);
    assert_eq!(log, "L(D,\"a\")=0;R(0);L(D,\"b 2\")=N;");
    assert_eq!(name.as_deref(), Some(&b"b 2"[..]));
    // Rewritten to empty: the C prints the empty string.
    c.rename_to = Vec::new();
    let (_, name, _) = check(&c);
    assert_eq!(name.as_deref(), Some(&b" 2"[..]));
}

/// The pool the grid's taken names come from.
const POOL: [&str; 8] = [
    "Color",
    "Color 2",
    "Color 3",
    "Color 2 2",
    " 2",
    "(null) 2",
    "b 2",
    "\u{e9} 2",
];

#[test]
fn grid_matches_c() {
    let names: [Option<&[u8]>; 7] = [
        None,
        Some(b""),
        Some(b"Color"),
        Some(b"Color 2"),
        Some(b"b"),
        Some("\u{e9}".as_bytes()),
        Some(b"\xff"),
    ];
    let mut cases = 0;
    for name in names {
        for mask in 0u32..(1 << POOL.len()) {
            let taken: Vec<Vec<u8>> = POOL
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, t)| t.as_bytes().to_vec())
                .collect();
            for null_taken in [false, true] {
                for (rename_at, rename_to) in [(-1, &b""[..]), (0, b"b"), (1, b""), (0, b"\xff")] {
                    let c = Case {
                        noise: (mask as u8).wrapping_mul(37),
                        null_dst: mask % 5 == 0,
                        name: name.map(<[u8]>::to_vec),
                        taken: taken.clone(),
                        null_taken,
                        rename_at,
                        rename_to: rename_to.to_vec(),
                    };
                    check(&c);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 7 * 256 * 2 * 4);
}

// ---------------------------------------------------------------------------
// filter_compatible()

fn compatible_run(
    f: Option<CompatibleFn>,
    noise: u8,
    s: u32,
    flt: u32,
    same: bool,
) -> (c_int, bool) {
    let mut unchanged = false;
    // SAFETY: the oracle builds and frees its own fixture.
    let out = unsafe { oracle_sfn_compatible_run(f, noise, s, flt, same, &mut unchanged) };
    assert!(out >= 0, "the fixture was made");
    (out, unchanged)
}

fn compatible_check(noise: u8, s: u32, flt: u32, same: bool) {
    let c = compatible_run(None, noise, s, flt, same);
    let rust = compatible_run(Some(filter_compatible), noise, s, flt, same);
    assert_eq!(c, rust, "{s:#x} {flt:#x} {same}");
    assert!(c.1, "the sources are unchanged");
}

#[test]
fn compatible_flag_pairs_match_c() {
    let bits = [1u32, 2, 4, 8, 0x10, 0x400, 0x8000_0000];
    let mut sets = Vec::new();
    for mask in 0u32..(1 << bits.len()) {
        sets.push(
            bits.iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .fold(0, |acc, (_, b)| acc | b),
        );
    }
    for (i, &s) in sets.iter().enumerate() {
        for &flt in &sets {
            compatible_check(i as u8, s, flt, false);
        }
        compatible_check(i as u8, s, 0, true);
    }
    // A video source refuses an audio filter; an audio and video one takes it.
    assert_eq!(compatible_run(None, 0, 1, 2, false).0, 0);
    assert_eq!(compatible_run(None, 0, 3, 2, false).0, 1);
}

// ---------------------------------------------------------------------------
// Mutants

/// Reads the name once, as a copy kept from the start.
unsafe extern "C" fn read_once_mutant(dst: *mut c_void, name: *const c_char) -> *mut c_char {
    // SAFETY: the oracle's live fixture, through its adapters.
    unsafe {
        let original = (!name.is_null()).then(|| CStr::from_ptr(name).to_bytes().to_vec());
        mutant_loop(dst, name, |n| numbered(original.as_deref(), n + 1), true)
    }
}

/// Numbers the tries from 1 ("Color 1").
unsafe extern "C" fn from_one_mutant(dst: *mut c_void, name: *const c_char) -> *mut c_char {
    // SAFETY: as above.
    unsafe {
        mutant_loop(
            dst,
            name,
            |n| numbered(Some(CStr::from_ptr(name).to_bytes()), n),
            true,
        )
    }
}

/// Never releases a filter it found.
unsafe extern "C" fn no_release_mutant(dst: *mut c_void, name: *const c_char) -> *mut c_char {
    // SAFETY: as above.
    unsafe {
        mutant_loop(
            dst,
            name,
            |n| numbered(Some(CStr::from_ptr(name).to_bytes()), n + 1),
            false,
        )
    }
}

/// Compares the flags the other way round.
unsafe extern "C" fn swapped_mutant(source: *mut c_void, filter: *mut c_void) -> bool {
    // SAFETY: the oracle's live sources.
    unsafe {
        let f = obs_source_filter_name_output_flags(filter);
        let s = obs_source_filter_name_output_flags(source);
        obs_source::source_filter_chain::compatible(f, s)
    }
}

fn numbered(name: Option<&[u8]>, n: i32) -> Vec<u8> {
    let mut out = name.unwrap_or(b"(null)").to_vec();
    out.extend_from_slice(format!(" {n}").as_bytes());
    out
}

/// The C's loop with the n-th retry's name from `next`.
unsafe fn mutant_loop(
    dst: *mut c_void,
    name: *const c_char,
    next: impl Fn(i32) -> Vec<u8>,
    release: bool,
) -> *mut c_char {
    // SAFETY: the oracle's live fixture, through its adapters; the result
    // is a bmem allocation the oracle frees.
    unsafe {
        let mut candidate = (!name.is_null())
            .then(|| CStr::from_ptr(name).to_owned())
            .filter(|n| !n.is_empty());
        let mut inc = 0;
        loop {
            let hit = obs_source_filter_name_lookup(
                dst,
                candidate.as_ref().map_or(core::ptr::null(), |c| c.as_ptr()),
            );
            if hit.is_null() {
                break;
            }
            if release {
                obs_source_filter_name_release(hit);
            }
            inc += 1;
            candidate = Some(CString::new(next(inc)).expect("no NUL"));
        }
        match candidate {
            Some(c) => {
                let bytes = c.as_bytes_with_nul();
                bmemdup(bytes.as_ptr().cast(), bytes.len()).cast()
            }
            None => core::ptr::null_mut(),
        }
    }
}

#[test]
fn the_comparison_rejects_mutants() {
    let mut renamed = case(Some("a"), &["a"]);
    renamed.rename_at = 0;
    renamed.rename_to = b"b".to_vec();
    assert_ne!(run(&renamed, None), run(&renamed, Some(read_once_mutant)));
    let taken = case(Some("Color"), &["Color"]);
    assert_ne!(run(&taken, None), run(&taken, Some(from_one_mutant)));
    assert_ne!(run(&taken, None), run(&taken, Some(no_release_mutant)));
    assert_ne!(
        compatible_run(None, 0, 1, 3, false),
        compatible_run(Some(swapped_mutant), 0, 1, 3, false)
    );
}

proptest! {
    #[test]
    fn random_cases_match_c(
        noise in any::<u8>(),
        null_dst in any::<bool>(),
        name in proptest::option::of(proptest::collection::vec(
            prop_oneof![Just(b'a'), Just(b' '), Just(b'2'), 1u8..=255], 0..5)),
        numbers in proptest::collection::vec(0u8..6, 0..=6),
        extra in proptest::collection::vec(proptest::collection::vec(1u8..=255, 0..4), 0..=2),
        null_taken in any::<bool>(),
        rename_at in -1i64..4,
        rename_to in proptest::collection::vec(1u8..=255, 0..6),
    ) {
        // The name itself (0) or "<name> N", as the C prints them, then a
        // few arbitrary names.
        let mut taken: Vec<Vec<u8>> = numbers
            .iter()
            .map(|&n| match n {
                0 => name.clone().unwrap_or_default(),
                n => numbered(name.as_deref(), i32::from(n)),
            })
            .chain(extra)
            .collect();
        taken.truncate(FILTERS);
        let c = Case {
            noise,
            null_dst,
            name,
            taken,
            null_taken,
            rename_at: rename_at as c_long,
            rename_to,
        };
        let (c_side, rust) = both(&c);
        prop_assert_eq!(&c_side, &rust);
        prop_assert!(c_side.2);
    }

    #[test]
    fn random_flags_match_c(noise in any::<u8>(), s in any::<u32>(), flt in any::<u32>(), same in any::<bool>()) {
        compatible_check(noise, s, flt, same);
    }
}
