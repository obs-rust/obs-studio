//! Tier 3: the verbatim C `move_would_recurse()` (over
//! `contains_source_cb()`) against the Rust export
//! `obs_scene_would_recurse_run()`, on the same real-layout scene, item and
//! sources and through the production adapter and the same recording
//! stand-in for `obs_source_enum_full_tree()`, which walks a scripted tree.
//! The walk logs (the root, every parent and child handed to the callback)
//! and the answer are compared field by field, over a grid of trees (none,
//! a chain, a diamond whose shared child shows twice, a wide tree, the
//! scene fixture of test_scene_would_recurse.c) with every scene source and
//! item source, and a proptest. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_would_recurse::obs_scene_would_recurse_run;
use proptest::prelude::*;

type CheckFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool;

const SOURCES: usize = 7;
const KIDS: usize = 3;
const NONE: u8 = 0xff;

/// `struct swrec_script` of `oracle/scene_would_recurse.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    kids: [[u8; KIDS]; SOURCES],
    to_source: u8,
    item_source: u8,
}

unsafe extern "C" {
    fn oracle_scene_would_recurse_probe(actual: CheckFn, script: *const Script) -> u32;
    fn oracle_scene_would_recurse_mutants() -> u32;
    fn oracle_scene_would_recurse_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, item and sources, live
    // for the call; the stand-in walk touches only them.
    unsafe { oracle_scene_would_recurse_probe(obs_scene_would_recurse_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_would_recurse_mutant_probe(index, script) }
}

/// Each source's children (always later sources).
type Tree = [&'static [u8]; SOURCES];

const TREES: &[Tree] = &[
    // No children.
    [&[], &[], &[], &[], &[], &[], &[]],
    // A chain.
    [&[1], &[2], &[3], &[4], &[], &[], &[]],
    // A diamond: 3 is reached twice.
    [&[1, 2], &[3], &[3, 4], &[], &[], &[], &[]],
    // A wide tree.
    [&[1, 2, 3], &[], &[], &[4, 5, 6], &[], &[], &[]],
    // test_scene_would_recurse.c: 0 B holds 1 C, 4 G and 2 D; C holds 3 A;
    // A holds G; D holds 5 E; E holds 6 the input.
    [&[1, 4, 2], &[3], &[5], &[4], &[], &[6], &[]],
];

fn script(tree: &Tree, to_source: u8, item_source: u8) -> Script {
    let mut kids = [[NONE; KIDS]; SOURCES];
    for (row, children) in kids.iter_mut().zip(tree) {
        row[..children.len()].copy_from_slice(children);
    }
    Script {
        kids,
        to_source,
        item_source,
    }
}

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for tree in TREES {
        for to in 0..SOURCES as u8 {
            for item in 0..SOURCES as u8 {
                scripts.push(script(tree, to, item));
            }
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(scripts.len(), TREES.len() * SOURCES * SOURCES);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_would_recurse_mutants() };
    assert!(mutants >= 7);
    let scripts = grid();
    for index in 0..mutants {
        assert!(
            scripts.iter().any(|s| mutant_probe(index, s) & 1 != 0),
            "mutant {index} is not caught"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    #[test]
    fn random_scripts_match_the_original(
        kids in proptest::array::uniform7(proptest::array::uniform3(0u8..8)),
        to_source in 0u8..8,
        item_source in 0u8..8,
    ) {
        // 7 stands for "no more children" (the stand-in skips a child that
        // is not later than its parent, so there is no cycle).
        let kids = kids.map(|row| row.map(|k| if k == 7 { NONE } else { k }));
        let script = Script { kids, to_source, item_source };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
