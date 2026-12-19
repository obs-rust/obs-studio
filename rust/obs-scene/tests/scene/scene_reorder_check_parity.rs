//! Tier 3: the verbatim C `sceneitems_check2()` (over
//! `build_current_order_info()`) against the Rust export
//! `obs_scene_reorder_check_run()`, on the same real-layout scenes, items and
//! sources and through the production adapter and the same recording
//! stand-ins for `full_lock()` and `full_unlock()`. The lock logs (which
//! scene, every scene's depth after each call) and the answer are compared
//! field by field, over a grid of item trees (plain scenes, a group in the
//! middle, empty groups, nested groups, two groups) and orders built from
//! the original's current pairs (unchanged, two entries swapped, one
//! dropped, one group cleared, a group's entries moved to the end), and a
//! proptest. No intentional differences.
use core::ffi::{c_int, c_void};
use obs_scene::ffi::scene_item_order::OrderInfo;
use obs_scene::ffi::scene_reorder_check::obs_scene_reorder_check_run;
use proptest::prelude::*;

type CheckFn = unsafe extern "C" fn(*mut c_void, *const OrderInfo, usize) -> c_int;

const ITEMS: usize = 6;
const SCENES: usize = 3;
const NONE: u8 = 0xff;

/// `struct src_script` of `oracle/scene_reorder_check.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chains: [[u8; ITEMS]; SCENES],
    group_of: [u8; ITEMS],
    edit: u8,
    a: u8,
    b: u8,
}

unsafe extern "C" {
    fn oracle_scene_reorder_check_probe(actual: CheckFn, script: *const Script) -> u32;
    fn oracle_scene_reorder_check_mutants() -> u32;
    fn oracle_scene_reorder_check_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, items and sources and
    // the order it passes, live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_reorder_check_probe(obs_scene_reorder_check_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_reorder_check_mutant_probe(index, script) }
}

/// An item tree: each scene's list and the scene each group item owns. A
/// group item only owns a later scene, so the tree has no cycle.
struct Tree {
    chains: [&'static [u8]; SCENES],
    groups: &'static [(u8, u8)],
}

const TREES: &[Tree] = &[
    // An empty scene.
    Tree {
        chains: [&[], &[], &[]],
        groups: &[],
    },
    // Plain items.
    Tree {
        chains: [&[0, 1, 2], &[], &[]],
        groups: &[],
    },
    // A group in the middle.
    Tree {
        chains: [&[0, 1, 2], &[3, 4], &[]],
        groups: &[(1, 1)],
    },
    // An empty group.
    Tree {
        chains: [&[0, 1], &[], &[]],
        groups: &[(0, 1)],
    },
    // A group nested in a group.
    Tree {
        chains: [&[1, 0], &[2, 3], &[4, 5]],
        groups: &[(1, 1), (2, 2)],
    },
    // Two groups side by side.
    Tree {
        chains: [&[0, 1], &[2, 3], &[4, 5]],
        groups: &[(0, 1), (1, 2)],
    },
];

/// The edits of `enum src_edit`.
const EDITS: u8 = 5;

fn script(tree: &Tree, edit: u8, a: u8, b: u8) -> Script {
    let mut chains = [[NONE; ITEMS]; SCENES];
    for (chain, items) in chains.iter_mut().zip(tree.chains) {
        chain[..items.len()].copy_from_slice(items);
    }
    let mut group_of = [NONE; ITEMS];
    for &(item, scene) in tree.groups {
        group_of[item as usize] = scene;
    }
    Script {
        chains,
        group_of,
        edit,
        a,
        b,
    }
}

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for tree in TREES {
        for edit in 0..EDITS {
            for a in 0..7 {
                for b in 0..7 {
                    scripts.push(script(tree, edit, a, b));
                }
            }
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(scripts.len(), TREES.len() * EDITS as usize * 49);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_reorder_check_mutants() };
    assert!(mutants >= 9);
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
        tree in 0..TREES.len(),
        edit in 0..EDITS,
        a in 0u8..8,
        b in 0u8..8,
    ) {
        let script = script(&TREES[tree], edit, a, b);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
