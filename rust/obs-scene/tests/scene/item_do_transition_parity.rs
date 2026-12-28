//! Tier 3: the verbatim C `obs_sceneitem_do_transition` (with
//! `stop_item_transition`) against the Rust export, on the same real-layout
//! item and through the production adapter and the same recording stand-ins
//! for every libobs call. The call logs (each call with its arguments, in
//! order, and whether the connect names `obs_sceneitem_transition_stop` and
//! the `"transition_stop"` signal) are compared. One intentional difference
//! (#7783): the adapter's references to the slots and the transition, taken
//! under the lock, are checked apart from the log (bit 2 of a probe).
use core::ffi::c_void;
use obs_scene::ffi::item_do_transition::obs_sceneitem_do_transition as export;
use proptest::prelude::*;

type DoTransition = unsafe extern "C" fn(*mut c_void, bool);

/// `struct do_script` of `oracle/sceneitem_do_transition.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    show: usize,
    hide: usize,
    source: usize,
    transitions: [usize; 2],
    running: [usize; 2],
    scene: usize,
    parent: usize,
    durations: [u32; 2],
    cx: u32,
    cy: u32,
    handlers: u32,
    visible: bool,
    null_item: bool,
}

unsafe extern "C" {
    fn oracle_sceneitem_do_transition_probe(actual: DoTransition, script: *const Script) -> u32;
    fn oracle_sceneitem_do_transition_mutants() -> u32;
    fn oracle_sceneitem_do_transition_mutant_probe(index: u32, script: *const Script) -> u32;
}

/// Stand-in addresses: nothing dereferences them.
const SHOW: usize = 0x1000;
const HIDE: usize = 0x2000;
const INPUT: usize = 0x3000;
const SCENE: usize = 0x4000;
const PARENT: usize = 0x5000;

fn probe(script: &Script) -> u32 {
    // SAFETY: the stand-ins only record the addresses, never dereference
    // them; the item is a real-layout zeroed item the oracle owns.
    unsafe { oracle_sceneitem_do_transition_probe(export, script) }
}

/// Items with and without each transition, running or not, NULL sources,
/// zero and set durations, every handler answer, both directions.
fn grid() -> impl Iterator<Item = Script> {
    let slots = [(0, 0), (SHOW, 0), (0, HIDE), (SHOW, HIDE)];
    let running = [[0, 0], [SHOW, 0], [0, HIDE], [SHOW, HIDE]];
    slots.into_iter().flat_map(move |(show, hide)| {
        running.into_iter().flat_map(move |running| {
            [0, INPUT].into_iter().flat_map(move |source| {
                [[0, 0], [500, 0], [0, 700]]
                    .into_iter()
                    .flat_map(move |durations| {
                        (0..3).flat_map(move |handlers| {
                            [false, true].into_iter().flat_map(move |visible| {
                                [false, true].into_iter().map(move |null_item| Script {
                                    show,
                                    hide,
                                    source,
                                    transitions: [hide, show],
                                    running,
                                    scene: SCENE,
                                    parent: PARENT,
                                    durations,
                                    cx: 32,
                                    cy: 48,
                                    handlers,
                                    visible,
                                    null_item,
                                })
                            })
                        })
                    })
            })
        })
    })
}

#[test]
fn every_item_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// `obs_sceneitem_get_transition()` answering independently of the item's
/// slots, and a NULL scene source.
#[test]
fn unrelated_answers_match_c() {
    for transition in [0, SHOW, HIDE, 0x6000] {
        for parent in [0, PARENT] {
            for visible in [false, true] {
                let script = Script {
                    show: SHOW,
                    hide: HIDE,
                    source: INPUT,
                    transitions: [transition, transition],
                    running: [SHOW, 0x6000],
                    scene: 0,
                    parent,
                    handlers: 1,
                    visible,
                    ..Script::default()
                };
                assert_eq!(probe(&script), 0, "{script:?}");
            }
        }
    }
}

/// Each planted mutant of the original differs from it on some item of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_sceneitem_do_transition_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_sceneitem_do_transition_mutant_probe(index, &script) };
                result & 1 != 0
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
    fn arbitrary_items_match_c(
        show in any::<usize>(),
        hide in any::<usize>(),
        source in any::<usize>(),
        transitions in any::<[usize; 2]>(),
        running in any::<[bool; 2]>(),
        scene in any::<usize>(),
        parent in any::<usize>(),
        durations in any::<[u32; 2]>(),
        cx in any::<u32>(),
        cy in any::<u32>(),
        handlers in 0u32..3,
        visible in any::<bool>(),
        null_item in any::<bool>(),
    ) {
        let script = Script {
            show,
            hide,
            source,
            transitions,
            running: [
                if running[0] { show } else { 0 },
                if running[1] { hide } else { 0 },
            ],
            scene,
            parent,
            durations,
            cx,
            cy,
            handlers,
            visible,
            null_item,
        };
        prop_assert_eq!(probe(&script), 0);
    }
}
