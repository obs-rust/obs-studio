//! Tier 3: the verbatim C `obs_sceneitem_transition_stop` against the Rust
//! export, through the production adapter and the same recording stand-ins
//! for its four libobs calls. The call logs (each call with its arguments, in
//! order, and whether a disconnect names the handler that ran and the
//! `"transition_stop"` signal) are compared. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::item_transition_stop::obs_sceneitem_transition_stop as export;
use proptest::prelude::*;

type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void);
unsafe extern "C" {
    fn oracle_sceneitem_transition_stop_probe(
        actual: Handler,
        parent: usize,
        calldata: usize,
        source: usize,
        handlers: u32,
    ) -> u32;
    fn oracle_sceneitem_transition_stop_missing(
        parent: usize,
        calldata: usize,
        handlers: u32,
        rust: Handler,
    ) -> u32;
    fn oracle_sceneitem_transition_stop_mutants() -> u32;
    fn oracle_sceneitem_transition_stop_mutant(index: u32) -> Option<Handler>;
}

/// Stand-in addresses: nothing dereferences them.
const PARENTS: [usize; 3] = [0, 0x1000, 0x2000];
const SOURCES: [usize; 4] = [0, 0x1000, 0x3000, usize::MAX & !0xf];
const CALLDATA: [usize; 2] = [0, 0x4000];
/// The handler lookup: NULL, a handler for a non-NULL source, a handler for
/// any source.
const HANDLERS: [u32; 3] = [0, 1, 2];

fn probe(actual: Handler, parent: usize, calldata: usize, source: usize, handlers: u32) -> u32 {
    // SAFETY: the stand-ins only record the addresses, never dereference
    // them; the handlers reach libobs only through those stand-ins.
    unsafe { oracle_sceneitem_transition_stop_probe(actual, parent, calldata, source, handlers) }
}

fn grid() -> impl Iterator<Item = (usize, usize, usize, u32)> {
    PARENTS.into_iter().flat_map(|parent| {
        CALLDATA.into_iter().flat_map(move |calldata| {
            SOURCES.into_iter().flat_map(move |source| {
                HANDLERS
                    .into_iter()
                    .map(move |handlers| (parent, calldata, source, handlers))
            })
        })
    })
}

/// Every parent, calldata, `"source"` (NULL, the parent itself, another,
/// a high address) and handler answer.
#[test]
fn every_signal_matches_c() {
    for (parent, calldata, source, handlers) in grid() {
        assert_eq!(
            probe(export, parent, calldata, source, handlers),
            0,
            "parent={parent:#x}, calldata={calldata:#x}, source={source:#x}, handlers={handlers}"
        );
    }
}

/// A calldata without `"source"` runs as the original on a NULL `"source"`
/// (the original's local is uninitialized there).
#[test]
fn missing_source_is_null() {
    for parent in PARENTS {
        for calldata in CALLDATA {
            for handlers in HANDLERS {
                // SAFETY: as in `probe`.
                let result = unsafe {
                    oracle_sceneitem_transition_stop_missing(parent, calldata, handlers, export)
                };
                assert_eq!(result, 0, "parent={parent:#x}, handlers={handlers}");
            }
        }
    }
}

/// Each planted mutant of the original differs from it on some signal of
/// the grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_sceneitem_transition_stop_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        // SAFETY: the index is in range.
        let mutant =
            unsafe { oracle_sceneitem_transition_stop_mutant(index) }.expect("mutant in range");
        assert!(
            grid().any(|(parent, calldata, source, handlers)| {
                probe(mutant, parent, calldata, source, handlers) & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn arbitrary_signals_match_c(
        parent in any::<usize>(),
        calldata in any::<usize>(),
        source in any::<usize>(),
        handlers in 0u32..3,
    ) {
        prop_assert_eq!(probe(export, parent, calldata, source, handlers), 0);
    }
}
