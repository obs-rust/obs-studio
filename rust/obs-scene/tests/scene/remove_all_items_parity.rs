//! Tier 3: the verbatim C `remove_all_items()` against the Rust export
//! `obs_scene_remove_all_items()`, on the same real-layout scene and items
//! and through the production adapter and the same recording stand-ins for
//! the scene's video and audio mutexes (under `full_lock()` and
//! `full_unlock()` as `obs-scene.c.h` defines them),
//! `obs_sceneitem_remove_internal()` (which unlinks the item and clears its
//! next) and `obs_sceneitem_release()`. The call logs (each call with its
//! item and the locks held at it, in order; then the scene's list) are
//! compared field by field, over every list of up to six distinct items, and
//! a proptest. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::remove_all_items::obs_scene_remove_all_items;
use proptest::prelude::*;

type WalkFn = unsafe extern "C" fn(*mut c_void);

const ITEMS: usize = 6;
const NONE: u8 = 0xff;

/// `struct rmall_script` of `oracle/scene_remove_all_items.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chain: [u8; ITEMS],
}

unsafe extern "C" {
    fn oracle_scene_remove_all_items_probe(actual: WalkFn, script: *const Script) -> u32;
    fn oracle_scene_remove_all_items_mutants() -> u32;
    fn oracle_scene_remove_all_items_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene and items it passes,
    // live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_remove_all_items_probe(obs_scene_remove_all_items, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_remove_all_items_mutant_probe(index, script) }
}

fn script(items: &[u8]) -> Script {
    let mut chain = [NONE; ITEMS];
    chain[..items.len()].copy_from_slice(items);
    Script { chain }
}

/// Every ordered list of distinct items out of six, the empty one included.
fn grid() -> Vec<Script> {
    fn extend(prefix: &mut Vec<u8>, out: &mut Vec<Script>) {
        out.push(script(prefix));
        if prefix.len() == ITEMS {
            return;
        }
        for i in 0..ITEMS as u8 {
            if !prefix.contains(&i) {
                prefix.push(i);
                extend(prefix, out);
                prefix.pop();
            }
        }
    }
    let mut out = Vec::new();
    extend(&mut Vec::new(), &mut out);
    out
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    // sum over k of 6!/(6-k)!
    assert_eq!(scripts.len(), 1957);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_remove_all_items_mutants() };
    assert!(mutants >= 10);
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
    fn random_lists_match_the_original(
        items in Just((0..ITEMS as u8).collect::<Vec<_>>()).prop_shuffle(),
        len in 0..=ITEMS,
    ) {
        let script = script(&items[..len]);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
