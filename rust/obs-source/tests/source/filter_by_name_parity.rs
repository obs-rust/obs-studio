//! Tier 3: the original C `obs_source_get_filter_by_name()` and the Rust
//! export on noise-filled real-header sources with a real filter mutex: the
//! filter returned, every reference taken, the lock, every other byte and
//! the log count.
//!
//! `obs_source_get_ref()` is the oracle's recording stand-in, so the
//! reference the lookup takes is visible on both sides.
use core::ffi::{c_char, c_long, c_void};
use obs_source::ffi::source_filter_by_name::obs_source_get_filter_by_name;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type GetFilterByName = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// The oracle's case: how many filters are listed, which name is looked
/// up, which filter refuses a reference, whether a source is passed, the
/// byte the fixture is filled with, and which filter has a NULL name (-1
/// for none; a private filter created without a name, #6485).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct BnCase {
    count: i8,
    lookup: i8,
    refuse: i8,
    present: u8,
    noise: u8,
    unnamed: i8,
}

unsafe extern "C" {
    fn oracle_filter_by_name_run(
        query: Option<GetFilterByName>,
        get: GetLog,
        set: SetLog,
        case: *const BnCase,
        out: *mut c_long,
        out_count: usize,
    ) -> bool;
}

/// The most filters a source lists (`BN_FILTERS`).
const FILTERS: usize = 4;
/// The names the oracle's filters store: the second and the third share
/// one (`bn_stored`).
const STORED: [&core::ffi::CStr; FILTERS] = [c"alpha", c"beta", c"beta", c"gamma"];
/// The names a lookup may ask for, then NULL (`bn_lookups`).
const LOOKUPS: [Option<&core::ffi::CStr>; FILTERS + 1] = [
    Some(c"alpha"),
    Some(c"beta"),
    Some(c"gamma"),
    Some(c"delta"),
    None,
];
/// `lookup` for NULL.
const NAME_NULL: i8 = 4;
/// What the oracle answers for NULL, and for a pointer that is no filter.
const NULL_FILTER: c_long = -1;
/// The out array of the oracle, by index (`BN_OUT_*`).
const RETURNED: usize = 0;
const REFS: usize = 1;
const REF_AT: usize = 2;
const UNLOCKED: usize = REF_AT + FILTERS;
const UNTOUCHED: usize = UNLOCKED + 1;
const LOGS: usize = UNTOUCHED + 1;
const LEVEL: usize = LOGS + 1;
const OUT: usize = LEVEL + 1;
/// `LOG_DEBUG`.
const LOG_DEBUG: c_long = 400;

/// What one call left: the out array.
type Seen = Vec<c_long>;

fn run(query: Option<GetFilterByName>, case: BnCase) -> Seen {
    let mut out: [c_long; OUT] = [0; OUT];
    // SAFETY: the isolated child owns the log handler. C builds a live
    // fixture, runs the call, records and frees it, and restores logging;
    // the out array is as long as passed.
    let built = unsafe {
        oracle_filter_by_name_run(
            query,
            base_get_log_handler,
            base_set_log_handler,
            &case,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    assert!(built, "{case:?}: fixture");
    out.to_vec()
}

/// Both sides alike on `case`; the original's observation.
fn compare_with(query: GetFilterByName, case: BnCase) -> Option<Seen> {
    let c = run(None, case);
    let rust = run(Some(query), case);
    (c == rust).then_some(c)
}

fn compare(case: BnCase) -> Seen {
    compare_with(obs_source_get_filter_by_name, case).unwrap_or_else(|| {
        panic!(
            "{case:?}: C {:?}, Rust {:?}",
            run(None, case),
            run(Some(obs_source_get_filter_by_name), case)
        )
    })
}

/// The first listed filter whose stored name is `lookup`, as the C's walk
/// finds it. The `unnamed` filter has no name, so it never matches.
fn first_match(count: i8, lookup: i8, unnamed: i8) -> Option<usize> {
    let name = LOOKUPS.get(usize::try_from(lookup).ok()?).copied()??;
    let unnamed = usize::try_from(unnamed).ok();
    (0..usize::try_from(count).ok()?)
        .find(|i| Some(*i) != unnamed && STORED.get(*i).copied() == Some(name))
}

/// A filter with a NULL name, at every place in every list, before and
/// after the match: it never matches, is never referenced, and the walk
/// goes on past it (#6485).
fn unnamed_filters_match_c() {
    let mut past = 0usize;
    for count in 0i8..=i8::try_from(FILTERS).unwrap() {
        for lookup in 0..NAME_NULL {
            for unnamed in 0..i8::try_from(FILTERS).unwrap() {
                let case = BnCase {
                    count,
                    lookup,
                    refuse: -1,
                    present: 1,
                    noise: 0xa5,
                    unnamed,
                };
                let seen = compare(case);
                assert_eq!(seen[LOGS], 0, "{case:?}");
                assert_eq!(seen[UNLOCKED], 1, "{case:?}");
                assert_eq!(seen[UNTOUCHED], 1, "{case:?}");
                match first_match(count, lookup, unnamed) {
                    Some(at) => {
                        past += usize::from(at > usize::try_from(unnamed).unwrap());
                        assert_eq!(seen[REFS], 1, "{case:?}");
                        assert_eq!(seen[REF_AT], c_long::try_from(at).unwrap(), "{case:?}");
                        assert_eq!(seen[RETURNED], c_long::try_from(at).unwrap(), "{case:?}");
                    }
                    None => {
                        assert_eq!(seen[REFS], 0, "{case:?}");
                        assert_eq!(seen[RETURNED], NULL_FILTER, "{case:?}");
                    }
                }
            }
        }
    }
    assert!(past > 0);
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    reason = "parity grid: one block per family of C case"
)]
fn get_filter_by_name_matches_c() {
    if !crate::output::isolated(concat!(module_path!(), "::get_filter_by_name_matches_c")) {
        return;
    }

    // NULL source, then a NULL name: one line, nothing walked or taken.
    for (present, lookup) in [(false, 0), (false, NAME_NULL), (true, NAME_NULL)] {
        let case = BnCase {
            count: 3,
            lookup,
            refuse: -1,
            present: u8::from(present),
            noise: 0x5a,
            unnamed: -1,
        };
        let seen = compare(case);
        assert_eq!((seen[LOGS], seen[LEVEL]), (1, LOG_DEBUG), "{case:?}");
        assert_eq!(seen[RETURNED], NULL_FILTER, "{case:?}");
        assert_eq!(seen[REFS], 0, "{case:?}");
    }

    // Every list length, every name and every filter that may refuse a
    // reference.
    let mut grid = 0u64;
    let mut found = 0usize;
    for count in 0i8..=i8::try_from(FILTERS).unwrap() {
        for lookup in 0..i8::try_from(FILTERS + 1).unwrap() {
            for refuse in -1..i8::try_from(FILTERS).unwrap() {
                for present in [0u8, 1] {
                    grid += 1;
                    let case = BnCase {
                        count,
                        lookup,
                        refuse,
                        present,
                        noise: u8::try_from(grid % 256).unwrap().wrapping_mul(37),
                        unnamed: -1,
                    };
                    let seen = compare(case);
                    // A NULL source or a NULL name stops before the walk,
                    // with one line each.
                    let logged = present == 0 || lookup == NAME_NULL;
                    assert_eq!(seen[LOGS], c_long::from(logged), "{case:?}");
                    let level = match logged {
                        true => LOG_DEBUG,
                        false => -1,
                    };
                    assert_eq!(seen[LEVEL], level, "{case:?}");
                    assert_eq!(seen[UNLOCKED], 1, "{case:?}");
                    assert_eq!(seen[UNTOUCHED], 1, "{case:?}");
                    if logged {
                        assert_eq!(seen[RETURNED], NULL_FILTER, "{case:?}");
                        assert_eq!(seen[REFS], 0, "{case:?}");
                        continue;
                    }
                    // The walk finds the first filter with the name, unless
                    // that filter refuses its reference.
                    let expected = match first_match(count, lookup, -1) {
                        Some(at) if refuse == i8::try_from(at).unwrap() => {
                            assert_eq!(seen[RETURNED], NULL_FILTER, "{case:?}");
                            assert_eq!(seen[REFS], 1, "{case:?}");
                            assert_eq!(seen[REF_AT], c_long::try_from(at).unwrap(), "{case:?}");
                            continue;
                        }
                        Some(at) => {
                            found += 1;
                            assert_eq!(seen[REFS], 1, "{case:?}");
                            assert_eq!(seen[REF_AT], c_long::try_from(at).unwrap(), "{case:?}");
                            c_long::try_from(at).unwrap()
                        }
                        None => {
                            assert_eq!(seen[REFS], 0, "{case:?}");
                            NULL_FILTER
                        }
                    };
                    assert_eq!(seen[RETURNED], expected, "{case:?}");
                }
            }
        }
    }
    assert!(found > 0);

    unnamed_filters_match_c();

    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(
            &(
                0..=4i8,
                0..=4i8,
                -1..=3i8,
                any::<bool>(),
                any::<u8>(),
                -1..=3i8,
            ),
            |(count, lookup, refuse, present, noise, unnamed)| {
                compare(BnCase {
                    count,
                    lookup,
                    refuse,
                    present: u8::from(present),
                    noise,
                    unnamed,
                });
                Ok(())
            },
        )
        .unwrap();
}
