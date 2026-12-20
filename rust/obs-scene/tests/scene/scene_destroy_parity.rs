//! Tier 3: the verbatim C `scene_destroy` against the Rust export
//! `obs_scene_destroy_run`, called directly and through the static wrapper of
//! the production adapter, on the same real-layout scenes through the same
//! recording stand-ins for `remove_all_items()` (which destroys the scenes
//! nested in the emptied one through the same entry), the two
//! `pthread_mutex_destroy()` calls and `bfree()`. The call logs (each call
//! with its scene and that scene's state at it, then every scene's final
//! state) are compared field by field. No intentional differences.
use core::ffi::c_void;

use obs_c_oracle::parity::cases;
use obs_scene::ffi::scene_destroy::obs_scene_destroy_run;
use proptest::prelude::*;

type DestroyFn = unsafe extern "C" fn(*mut c_void);

const SCENES: usize = 5;
const NONE: u8 = 0xff;

/// `struct sdestroy_script` of `oracle/scene_destroy.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    count: u8,
    parent: [u8; SCENES],
}

unsafe extern "C" {
    fn oracle_scene_destroy_probe(actual: DestroyFn, script: *const Script) -> u32;
    fn oracle_scene_destroy_mutants() -> u32;
    fn oracle_scene_destroy_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes it passes, on this
    // thread only; the stand-ins never touch a real mutex or allocation.
    unsafe { oracle_scene_destroy_probe(obs_scene_destroy_run, script) }
}

/// The script for `count` scenes where scene `i` (from 1) is held by
/// `parents[i - 1]` (an earlier scene).
fn script(parents: &[u8]) -> Script {
    let mut parent = [NONE; SCENES];
    parent[1..=parents.len()].copy_from_slice(parents);
    Script {
        count: u8::try_from(parents.len() + 1).expect("at most five scenes"),
        parent,
    }
}

/// Every tree of one to five scenes rooted at scene 0 (each scene's parent
/// an earlier one): an empty scene, nested scenes and groups, siblings and
/// chains.
fn grid() -> Vec<Script> {
    let mut out = vec![script(&[])];
    let mut layer: Vec<Vec<u8>> = vec![vec![]];
    for depth in 1..SCENES {
        let mut next = Vec::new();
        for parents in &layer {
            for p in 0..u8::try_from(depth).expect("small") {
                let mut parents = parents.clone();
                parents.push(p);
                out.push(script(&parents));
                next.push(parents);
            }
        }
        layer = next;
    }
    out
}

#[test]
fn every_tree_matches_c() {
    let grid = grid();
    assert_eq!(grid.len(), 1 + 1 + 2 + 6 + 24);
    for script in grid {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the original differs from it on some tree.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_destroy_mutants() };
    assert_eq!(count, 10);
    for index in 0..count {
        assert!(
            grid().iter().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_scene_destroy_mutant_probe(index, script) != 0 }
            }),
            "mutant {index} survived"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn random_trees_match_c(raw in proptest::collection::vec(any::<u8>(), 0..SCENES)) {
        let parents: Vec<u8> = raw
            .iter()
            .enumerate()
            .map(|(i, &r)| r % u8::try_from(i + 1).expect("small"))
            .collect();
        let script = script(&parents);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
