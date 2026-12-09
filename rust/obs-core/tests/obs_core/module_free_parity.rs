//! Tier 3: `free_module` against the original C (#6361), on the recording
//! fixture of `oracle/module_free.c`.
//!
//! Every combination of the library, `free_locale`, `loaded`, `unload`,
//! metadata and NULL-path flags; the victim at every position of the enabled
//! and the disabled list, on neither list, on the list its load state does not
//! name, and NULL; every load state; registration lists of zero to three ids;
//! plus 256 random graphs. The trace (callbacks and every allocation released,
//! in order), both lists afterwards, the victim's unreleased allocations and
//! any release of another module's must match.

use core::ffi::{CStr, c_char, c_void};
use std::sync::{Mutex, MutexGuard};

use obs_core::ffi::module_free::free_module;
use proptest::prelude::*;

const MODULES: usize = 6;
const LISTS: usize = 4;
const NULL_VICTIM: u8 = 0xff;

const LIBRARY: u8 = 0x01;
const FREE_LOCALE: u8 = 0x02;
const LOADED: u8 = 0x04;
const UNLOAD: u8 = 0x08;
const METADATA: u8 = 0x10;
const NULL_PATHS: u8 = 0x20;

/// `OBS_MODULE_ENABLED`.
const ENABLED: u8 = 1;
/// `OBS_MODULE_DISABLED`.
const DISABLED: u8 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Case {
    count: u8,
    victim: u8,
    enabled_len: u8,
    disabled_len: u8,
    enabled: [u8; MODULES],
    disabled: [u8; MODULES],
    flags: [u8; MODULES],
    state: [u8; MODULES],
    list_len: [[u8; LISTS]; MODULES],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Outcome {
    trace: [c_char; 512],
    enabled_after: [u8; MODULES + 1],
    enabled_after_len: u8,
    disabled_after: [u8; MODULES + 1],
    disabled_after_len: u8,
    victim_unreleased: u16,
    others_released: u16,
}

#[derive(Debug, PartialEq, Eq)]
struct Report {
    trace: String,
    enabled: Vec<u8>,
    disabled: Vec<u8>,
    victim_unreleased: u16,
    others_released: u16,
}

type FreeFn = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn oracle_module_free_run(
        candidate: Option<FreeFn>,
        case: *const Case,
        out: *mut Outcome,
    ) -> bool;
}

fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn run(candidate: Option<FreeFn>, case: &Case) -> Report {
    // SAFETY: plain data; the fixture zeroes it before reporting.
    let mut out: Outcome = unsafe { core::mem::zeroed() };
    // SAFETY: a valid case and output; the fixture validates the indices.
    let ok = unsafe { oracle_module_free_run(candidate, case, &raw mut out) };
    assert!(ok, "fixture refused {case:?}");
    Report {
        // SAFETY: the fixture NUL-terminates the trace.
        trace: unsafe { CStr::from_ptr(out.trace.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
        enabled: out.enabled_after[..usize::from(out.enabled_after_len)].to_vec(),
        disabled: out.disabled_after[..usize::from(out.disabled_after_len)].to_vec(),
        victim_unreleased: out.victim_unreleased,
        others_released: out.others_released,
    }
}

fn both(case: &Case) -> Report {
    let _guard = lock();
    let original = run(None, case);
    let rust = run(Some(free_module), case);
    assert_eq!(rust, original, "{case:?}");
    if case.victim != NULL_VICTIM {
        assert_eq!(original.victim_unreleased, 0, "{case:?}");
    }
    assert_eq!(original.others_released, 0, "{case:?}");
    original
}

fn graph(enabled: &[u8], disabled: &[u8], extra: u8) -> Case {
    let mut case = Case {
        count: (enabled.len() + disabled.len()) as u8 + extra,
        ..Case::default()
    };
    case.enabled_len = enabled.len() as u8;
    case.enabled[..enabled.len()].copy_from_slice(enabled);
    case.disabled_len = disabled.len() as u8;
    case.disabled[..disabled.len()].copy_from_slice(disabled);
    for &id in enabled {
        case.state[usize::from(id)] = ENABLED;
    }
    for &id in disabled {
        case.state[usize::from(id)] = DISABLED;
    }
    case
}

#[test]
fn callback_and_release_flags_match_original_c() {
    for flags in 0..64u8 {
        for lists in [[0, 0, 0, 0], [1, 2, 3, 0], [3, 3, 3, 3]] {
            let mut case = graph(&[0, 1], &[2], 0);
            case.victim = 1;
            case.flags[1] = flags;
            case.list_len[1] = lists;
            let report = both(&case);
            let locale = flags & (LIBRARY | FREE_LOCALE) == LIBRARY | FREE_LOCALE;
            let unload = flags & (LIBRARY | LOADED | UNLOAD) == LIBRARY | LOADED | UNLOAD;
            assert_eq!(report.trace.starts_with('L'), locale, "{flags:06b}");
            assert_eq!(report.trace.contains('U'), unload, "{flags:06b}");
            assert_eq!(report.trace.contains("fT1"), flags & METADATA != 0);
            assert_eq!(report.trace.contains("fn1"), flags & NULL_PATHS == 0);
        }
    }
}

#[test]
fn every_position_on_either_list_matches_original_c() {
    for len in 1..=4u8 {
        for victim in 0..len {
            let own: Vec<u8> = (0..len).collect();
            let other: Vec<u8> = (len..len + 2).collect();
            let mut enabled_case = graph(&own, &other, 0);
            enabled_case.victim = victim;
            let report = both(&enabled_case);
            let expected: Vec<u8> = own.iter().copied().filter(|&id| id != victim).collect();
            assert_eq!(report.enabled, expected);
            assert_eq!(report.disabled, other);

            let mut disabled_case = graph(&other, &own, 0);
            disabled_case.victim = victim;
            let report = both(&disabled_case);
            assert_eq!(report.enabled, other);
            assert_eq!(report.disabled, expected);
        }
    }
}

#[test]
fn every_load_state_and_stray_module_matches_original_c() {
    for state in 0..=6u8 {
        // On the enabled list, on the disabled list, and on neither.
        for (enabled, disabled, extra) in [
            (&[0u8, 1][..], &[2u8][..], 0u8),
            (&[2u8][..], &[0u8, 1][..], 0u8),
            (&[1u8][..], &[2u8][..], 1u8),
        ] {
            let mut case = graph(enabled, disabled, extra);
            case.victim = 0;
            case.state[0] = state;
            both(&case);
        }
    }
}

#[test]
fn null_module_matches_original_c() {
    let mut case = graph(&[0, 1], &[2], 0);
    case.victim = NULL_VICTIM;
    let report = both(&case);
    assert_eq!(report.trace, "");
    assert_eq!(report.enabled, [0, 1]);
    assert_eq!(report.disabled, [2]);
}

fn arbitrary_case() -> impl Strategy<Value = Case> {
    (
        1..=MODULES,
        proptest::collection::vec(0u8..=6, MODULES),
        proptest::collection::vec(0u8..64, MODULES),
        proptest::collection::vec(proptest::array::uniform4(0u8..4), MODULES),
        any::<prop::sample::Index>(),
        any::<bool>(),
        Just((0..MODULES as u8).collect::<Vec<u8>>()).prop_shuffle(),
        proptest::collection::vec(0u8..3, MODULES),
    )
        .prop_map(
            |(count, states, flags, lists, victim, null_victim, order, home)| {
                let mut case = Case {
                    count: count as u8,
                    ..Case::default()
                };
                for &id in order.iter().filter(|&&id| usize::from(id) < count) {
                    match home[usize::from(id)] {
                        0 => {
                            case.enabled[usize::from(case.enabled_len)] = id;
                            case.enabled_len += 1;
                        }
                        1 => {
                            case.disabled[usize::from(case.disabled_len)] = id;
                            case.disabled_len += 1;
                        }
                        _ => {}
                    }
                }
                case.state[..count].copy_from_slice(&states[..count]);
                case.flags[..count].copy_from_slice(&flags[..count]);
                case.list_len[..count].copy_from_slice(&lists[..count]);
                case.victim = if null_victim {
                    NULL_VICTIM
                } else {
                    victim.index(count) as u8
                };
                case
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_graphs_match_original_c(case in arbitrary_case()) {
        both(&case);
    }
}
