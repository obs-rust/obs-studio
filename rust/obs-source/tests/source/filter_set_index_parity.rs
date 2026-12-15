//! Tier 3: the original C `obs_source_filter_set_index()` and the Rust
//! export on noise-filled real-header sources with a real signal handler:
//! the list, every filter's target, the `reorder_filters` signal (count,
//! calldata, lock state, the list it saw), every other byte, the lock and
//! the exact log line.
use core::ffi::{CStr, c_char, c_long, c_void};
use obs_source::ffi::source_filter_set_index::obs_source_filter_set_index;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type SetIndex = unsafe extern "C" fn(*mut c_void, *mut c_void, usize);
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn oracle_sfi_run(
        set_index: Option<SetIndex>,
        get: GetLog,
        set: SetLog,
        present: bool,
        noise: u8,
        count: usize,
        which: usize,
        index: usize,
        out: *mut c_long,
        message: *mut c_char,
        message_size: usize,
    ) -> bool;
    fn oracle_sfi_layout(which: usize) -> usize;
}

/// The most filters a chain gets (`SFI_FILTERS`).
const FILTERS: usize = 7;
/// `which` for the filter that is on no list.
const OUTSIDER: usize = FILTERS;
/// `which` for a NULL filter.
const NULL_FILTER: usize = FILTERS + 1;
/// The out array of the oracle, by index (`SFI_OUT_*`): the id of the
/// filter at each slot, each filter's target, then what the signal saw and
/// the checks that hold on every call.
const ORDER: usize = 0;
const TARGETS: usize = ORDER + FILTERS;
const SIGNALS: usize = TARGETS + FILTERS;
const SIGNAL_SOURCE: usize = SIGNALS + 1;
const SIGNAL_UNLOCKED: usize = SIGNALS + 2;
const SIGNAL_LIST: usize = SIGNALS + 3;
const UNCHANGED: usize = SIGNALS + 4;
const UNLOCKED: usize = SIGNALS + 5;
const LOGS: usize = SIGNALS + 6;
const LEVEL: usize = SIGNALS + 7;
const GLOBAL_SIGNALS: usize = SIGNALS + 8;
const OUT: usize = SIGNALS + 9;
/// What a filter's target slot holds: untouched, the source, or the id of a
/// filter of the fixture (`SFI_TARGET_*`).
const UNTOUCHED: c_long = -3;
const SOURCE: c_long = -2;
/// `LOG_DEBUG`.
const LOG_DEBUG: c_long = 400;

/// What one call left: the out array and the log line.
type Seen = (Vec<c_long>, String);

#[derive(Clone, Copy, Debug)]
struct Case {
    present: bool,
    noise: u8,
    count: usize,
    which: usize,
    index: usize,
}

fn run(set_index: Option<SetIndex>, case: Case) -> Seen {
    let mut out: [c_long; OUT] = [0; OUT];
    let mut buffer = [0 as c_char; 128];
    // SAFETY: the isolated child owns the log handler. C builds a live
    // fixture, runs the call, records and frees it, and restores logging;
    // both buffers are as long as passed.
    let built = unsafe {
        oracle_sfi_run(
            set_index,
            base_get_log_handler,
            base_set_log_handler,
            case.present,
            case.noise,
            case.count,
            case.which,
            case.index,
            out.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
        )
    };
    assert!(built, "{case:?}: fixture");
    // SAFETY: the oracle NUL-terminated the buffer.
    let message = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    (out.to_vec(), message)
}

/// Both sides alike on `case`; the original's observation.
fn compare_with(set_index: SetIndex, case: Case) -> Option<Seen> {
    let c = run(None, case);
    let rust = run(Some(set_index), case);
    (c == rust).then_some(c)
}

fn compare(case: Case) -> Seen {
    let seen = compare_with(obs_source_filter_set_index, case).unwrap_or_else(|| {
        panic!(
            "{case:?}: C {:?}, Rust {:?}",
            run(None, case),
            run(Some(obs_source_filter_set_index), case)
        )
    });
    // Nothing but a filter_target written, the lock free afterwards, and no
    // global signal: obs_source_dosignal(source, NULL, ...).
    assert_eq!(seen.0[UNCHANGED], 1, "{case:?}");
    assert_eq!(seen.0[UNLOCKED], 1, "{case:?}");
    assert_eq!(seen.0[GLOBAL_SIGNALS], 0, "{case:?}");
    if seen.0[SIGNALS] != 0 {
        // On the source's own handler, with the source as calldata, after
        // the unlock, and the list already moved when it ran.
        assert_eq!(seen.0[SIGNAL_SOURCE], 1, "{case:?}");
        assert_eq!(seen.0[SIGNAL_UNLOCKED], 1, "{case:?}");
        assert_eq!(seen.0[SIGNAL_LIST], 1, "{case:?}");
    }
    seen
}

/// The list after `filter` moves from `idx` to `index`, as `da_move_item()`
/// leaves it.
fn moved(count: usize, idx: usize, index: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..count).collect();
    if idx != index {
        let filter = list.remove(idx);
        list.insert(index, filter);
    }
    list
}

/// The targets of a retargeted list, by the id of the filter holding each.
fn retargeted(list: &[usize]) -> Vec<(usize, c_long)> {
    list.iter()
        .enumerate()
        .map(|(i, filter)| match list.get(i + 1) {
            Some(next) => (*filter, c_long::try_from(*next).unwrap()),
            None => (*filter, SOURCE),
        })
        .collect()
}

const SOURCE_LINE: &str = "obs_source_filter_set_index: Null 'source' parameter";
const FILTER_LINE: &str = "obs_source_filter_set_index: Null 'filter' parameter";

#[test]
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "parity grid: one block per family of C case"
)]
fn set_index_matches_c() {
    if !crate::output::isolated(concat!(module_path!(), "::set_index_matches_c")) {
        return;
    }
    // SAFETY: plain reads of the oracle's constants.
    assert_eq!(
        unsafe { [oracle_sfi_layout(0), oracle_sfi_layout(1)] },
        [OUT, FILTERS]
    );

    // NULL source, then a NULL filter: one line, nothing read or moved.
    for index in [0, 3] {
        for (present, which, line) in [
            (false, 0, SOURCE_LINE),
            (false, NULL_FILTER, SOURCE_LINE),
            (true, NULL_FILTER, FILTER_LINE),
        ] {
            let case = Case {
                present,
                noise: 0x5a,
                count: 3,
                which,
                index,
            };
            let (out, message) = compare(case);
            assert_eq!(
                (out[LOGS], out[LEVEL], message.as_str()),
                (1, LOG_DEBUG, line)
            );
            assert_eq!(out[SIGNALS], 0);
            assert!(
                out[TARGETS..TARGETS + FILTERS]
                    .iter()
                    .all(|t| *t == UNTOUCHED)
            );
        }
    }

    // Every list of up to 7 filters, every listed filter and one that is
    // not, and every position a listed filter can reach.
    let mut grid = 0u64;
    let mut moves = 0usize;
    for count in 0..=FILTERS {
        for which in (0..count).chain([OUTSIDER]) {
            let positions: Vec<usize> = if which == OUTSIDER {
                vec![0, count.saturating_sub(1)]
            } else {
                (0..count).collect()
            };
            for index in positions {
                grid += 1;
                if count >= 5 && !obs_c_oracle::parity::keep(grid) {
                    continue;
                }
                let case = Case {
                    present: true,
                    noise: u8::try_from(grid % 256).unwrap().wrapping_mul(37),
                    count,
                    which,
                    index,
                };
                let (out, message) = compare(case);
                assert_eq!((out[LOGS], message.as_str()), (0, ""), "{case:?}");
                let list = match which == OUTSIDER {
                    true => (0..count).collect::<Vec<_>>(),
                    false => moved(count, which, index),
                };
                for (slot, filter) in list.iter().enumerate() {
                    assert_eq!(
                        out[ORDER + slot],
                        c_long::try_from(*filter).unwrap(),
                        "{case:?}"
                    );
                }
                for slot in count..FILTERS {
                    assert_eq!(
                        out[ORDER + slot],
                        c_long::try_from(slot).unwrap(),
                        "{case:?}"
                    );
                }
                if which == OUTSIDER {
                    // Nothing found: nothing moved, retargeted or signalled.
                    assert_eq!(out[SIGNALS], 0, "{case:?}");
                    assert!(
                        out[TARGETS..TARGETS + FILTERS]
                            .iter()
                            .all(|t| *t == UNTOUCHED)
                    );
                    continue;
                }
                // Found: every listed filter retargeted, one signal, even
                // when the index is the one it had.
                assert_eq!(out[SIGNALS], 1, "{case:?}");
                moves += 1;
                for (filter, target) in retargeted(&list) {
                    assert_eq!(out[TARGETS + filter], target, "{case:?}");
                }
                for filter in count..FILTERS {
                    assert_eq!(out[TARGETS + filter], UNTOUCHED, "{case:?}");
                }
            }
        }
    }
    assert!(moves > 0);

    // A listed filter asked to move to the count or past it (#6511): found,
    // then nothing moved, retargeted or signalled, on both sides. The
    // indexes ascend, so a side that still moves fails at `count`, inside
    // the fixture's array, before an index that would leave it.
    for count in 1..=FILTERS {
        for which in 0..count {
            for index in [count, FILTERS, FILTERS + 1, usize::MAX - 1, usize::MAX] {
                let case = Case {
                    present: true,
                    noise: u8::try_from((count * 7 + which) % 256).unwrap(),
                    count,
                    which,
                    index,
                };
                let (out, message) = compare(case);
                assert_eq!((out[LOGS], message.as_str()), (0, ""), "{case:?}");
                assert_eq!(out[SIGNALS], 0, "{case:?}");
                assert_eq!(out[UNCHANGED], 1, "{case:?}");
                for slot in 0..FILTERS {
                    assert_eq!(
                        out[ORDER + slot],
                        c_long::try_from(slot).unwrap(),
                        "{case:?}"
                    );
                    assert_eq!(out[TARGETS + slot], UNTOUCHED, "{case:?}");
                }
            }
        }
    }

    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(
            &(
                any::<(bool, u8)>(),
                0..=FILTERS,
                0..=NULL_FILTER,
                0..FILTERS,
            ),
            |((present, noise), count, which, index)| {
                compare(Case {
                    present,
                    noise,
                    count,
                    which,
                    index,
                });
                Ok(())
            },
        )
        .unwrap();
}
