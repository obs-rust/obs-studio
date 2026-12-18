//! Tier 3 for `get_sceneitem_parent_group()` (#7222): the unchanged C of
//! `obs-sceneitem-parent-group.c.h` against the Rust export
//! `obs_sceneitem_parent_group_run()`, which reads the same real-layout
//! scene, items and sources through the production adapter. Compares the
//! result and every byte of the fixture over a grid of scenes and a
//! proptest; planted mutants of the original show the probe catches each
//! broken rule. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::item_parent_group::obs_sceneitem_parent_group_run;
use proptest::prelude::*;

const ITEMS: usize = 6;
/// `child_at` for the item outside the scene's list.
const OUTSIDE: u8 = 255;

/// `struct pg_script` of `oracle/sceneitem_parent_group.c`. A scene choice
/// is 0..2 for the oracle's three scenes (the walk runs on the first) and 3
/// for NULL.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    count: u8,
    child_at: u8,
    child_is_group: u8,
    child_parent: u8,
    is_group: [u8; ITEMS],
    sub: [u8; ITEMS],
    removed: u8,
    pad: [u8; 3],
}

type Walk = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

unsafe extern "C" {
    fn oracle_sceneitem_parent_group_probe(
        actual: Walk,
        script: *const Script,
        index: *mut i32,
    ) -> u32;
    fn oracle_sceneitem_parent_group_mutants() -> u32;
    fn oracle_sceneitem_parent_group_mutant_probe(mutant: u32, script: *const Script) -> u32;
    fn oracle_sceneitem_parent_group_script_size() -> usize;
}

/// The probe's bits and the original's result index (-1 for NULL).
fn probe(script: &Script) -> (u32, i32) {
    let mut index = -3;
    // SAFETY: the oracle builds its own fixture from the script and passes
    // only its scene and one of its items to the export.
    let bits = unsafe {
        oracle_sceneitem_parent_group_probe(obs_sceneitem_parent_group_run, script, &mut index)
    };
    (bits, index)
}

fn check(script: &Script) -> i32 {
    let (bits, index) = probe(script);
    assert_eq!(bits, 0, "{script:?}");
    assert!(index >= -1, "{script:?}");
    index
}

fn mutant_caught(mutant: u32, script: &Script) -> bool {
    // SAFETY: as `probe`, with a planted mutant in place of the export.
    unsafe { oracle_sceneitem_parent_group_mutant_probe(mutant, script) & 1 != 0 }
}

#[test]
fn script_matches_the_oracle_layout() {
    // SAFETY: a pure size query.
    assert_eq!(
        unsafe { oracle_sceneitem_parent_group_script_size() },
        size_of::<Script>()
    );
}

/// Every scene of up to four items with each group flag and sub-scene, for
/// an outside item (group or not) and two listed ones, with each parent.
fn grid() -> impl Iterator<Item = Script> {
    (0..=4u8).flat_map(|count| {
        let n = usize::from(count);
        (0..1u32 << n).flat_map(move |groups| {
            (0..4u32.pow(u32::from(count))).flat_map(move |subs| {
                [(OUTSIDE, 0), (OUTSIDE, 1), (0, 0), (1, 0)]
                    .into_iter()
                    .filter(move |&(at, _)| at == OUTSIDE || usize::from(at) < n)
                    .flat_map(move |(child_at, child_is_group)| {
                        (0..4u8).map(move |child_parent| {
                            let mut s = Script {
                                count,
                                child_at,
                                child_is_group,
                                child_parent,
                                ..Script::default()
                            };
                            for i in 0..n {
                                s.is_group[i] = u8::from(groups >> i & 1 != 0);
                                s.sub[i] = (subs >> (2 * i) & 3) as u8;
                            }
                            s
                        })
                    })
            })
        })
    })
}

#[test]
fn grid_matches_the_original() {
    let mut found = 0usize;
    let mut total = 0usize;
    for script in grid() {
        total += 1;
        if check(&script) >= 0 {
            found += 1;
        }
    }
    // The grid reaches both a found group and none.
    assert!(found > 0 && found < total, "{found} of {total}");
}

#[test]
fn every_mutant_is_caught() {
    // SAFETY: a pure count query.
    let mutants = unsafe { oracle_sceneitem_parent_group_mutants() };
    assert!(mutants > 0);
    for mutant in 0..mutants {
        let caught = grid()
            .chain(grid().map(|s| Script { removed: 1, ..s }))
            .any(|s| mutant_caught(mutant, &s));
        assert!(caught, "mutant {mutant} survives the grid");
    }
}

fn arb_script() -> impl Strategy<Value = Script> {
    (
        0..=ITEMS as u8,
        prop_oneof![Just(OUTSIDE), 0..ITEMS as u8],
        0..2u8,
        0..4u8,
        prop::array::uniform6(0..2u8),
        prop::array::uniform6(0..4u8),
        0..2u8,
    )
        .prop_map(
            |(count, child_at, child_is_group, child_parent, is_group, sub, removed)| Script {
                count,
                child_at,
                child_is_group,
                child_parent,
                is_group,
                sub,
                removed,
                pad: [0; 3],
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn parent_group_matches_c(script in arb_script()) {
        let (bits, index) = probe(&script);
        prop_assert_eq!(bits, 0);
        prop_assert!(index >= -1);
    }
}
