//! Tier 3: the verbatim C `update_transforms_and_prune_sources()` against
//! the Rust export `obs_scene_update_transforms_and_prune_sources()`, on the
//! same real-layout scenes, items and sources and through the production
//! adapter and the same recording stand-ins for the scenes' video mutexes,
//! the group resize flag, `obs_source_removed()`,
//! `obs_sceneitem_remove_internal()` (which unlinks the item and clears its
//! next), `item_needs_transform_update()`, `update_item_transform()` and
//! `resize_group()`. The call logs (each call with its item and flag and
//! the video locks held at it, in order; then every scene's list and the
//! release list) are compared field by field, over a grid of item trees
//! (plain scenes, groups, empty groups, nested groups), removed sources,
//! pending transforms, group flags and the scene size flag, and a proptest.
//! No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::update_transforms::obs_scene_update_transforms_and_prune_sources;
use proptest::prelude::*;

type WalkFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, bool);

const ITEMS: usize = 6;
const SCENES: usize = 3;
const NONE: u8 = 0xff;

/// `struct sut_script` of `oracle/scene_update_transforms.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chains: [[u8; ITEMS]; SCENES],
    group_of: [u8; ITEMS],
    removed: u32,
    needs: u32,
    flags: u32,
    scene_size_changed: bool,
}

unsafe extern "C" {
    fn oracle_scene_update_transforms_probe(actual: WalkFn, script: *const Script) -> u32;
    fn oracle_scene_update_transforms_mutants() -> u32;
    fn oracle_scene_update_transforms_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, items, sources and
    // release list it passes, live for the call; the stand-ins touch only
    // them.
    unsafe {
        oracle_scene_update_transforms_probe(obs_scene_update_transforms_and_prune_sources, script)
    }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_update_transforms_mutant_probe(index, script) }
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

fn script(tree: &Tree, removed: u32, needs: u32, flags: u32, scene_size_changed: bool) -> Script {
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
        removed,
        needs,
        flags,
        scene_size_changed,
    }
}

const NEEDS: [u32; 6] = [0, 0b00_0001, 0b01_0010, 0b10_1100, 0b11_1111, 0b00_0110];
const FLAGS: [u32; 4] = [0, 0b00_0001, 0b00_0010, 0b00_0100];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for tree in TREES {
        for removed in 0..64 {
            for needs in NEEDS {
                for flags in FLAGS {
                    for scene_size_changed in [false, true] {
                        scripts.push(script(tree, removed, needs, flags, scene_size_changed));
                    }
                }
            }
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(
        scripts.len(),
        TREES.len() * 64 * NEEDS.len() * FLAGS.len() * 2
    );
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_update_transforms_mutants() };
    assert!(mutants >= 15);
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
        removed in 0u32..64,
        needs in 0u32..64,
        flags in 0u32..64,
        scene_size_changed: bool,
    ) {
        let script = script(&TREES[tree], removed, needs, flags, scene_size_changed);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
