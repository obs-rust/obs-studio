//! Tier 3: the verbatim C `signal_reorder`, `signal_refresh` and
//! `signal_item_remove` against the Rust exports
//! `obs_scene_signal_reorder_run`, `obs_scene_signal_refresh_run` and
//! `obs_scene_signal_item_remove_run`, called directly and through the static
//! wrappers of the production adapter, on the same real-layout scenes and
//! items through the same recording stand-in for `signal_parent()`. The logs
//! (each signal's scene, command, calldata state, `"item"` entry and whether
//! `"scene"` could be set) are compared. No intentional differences.
use core::ffi::c_void;

use obs_c_oracle::parity::cases;
use obs_scene::ffi::scene_signals::{
    obs_scene_signal_item_remove_run, obs_scene_signal_refresh_run, obs_scene_signal_reorder_run,
};
use proptest::prelude::*;

type SignalFn = unsafe extern "C" fn(*mut c_void);
type ItemRemoveFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const ITEMS: usize = 3;
const STEPS: usize = 6;

/// `struct ssig_script` of `oracle/scene_signals.c`. Scenes are numbered
/// from 1; 0 is NULL.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    parents: [u32; ITEMS],
    steps: u32,
    op: [u32; STEPS],
    arg: [u32; STEPS],
    item: [u32; STEPS],
}

unsafe extern "C" {
    fn oracle_scene_signals_probe(
        reorder: SignalFn,
        refresh: SignalFn,
        item_remove: ItemRemoveFn,
        script: *const Script,
    ) -> u32;
    fn oracle_scene_signals_mutants() -> u32;
    fn oracle_scene_signals_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes and items it passes, on
    // this thread only, and signals through its recording stand-in.
    unsafe {
        oracle_scene_signals_probe(
            obs_scene_signal_reorder_run,
            obs_scene_signal_refresh_run,
            obs_scene_signal_item_remove_run,
            script,
        )
    }
}

/// A step is `(op, arg, item)`: op 0 reorders item `arg`, 1 refreshes scene
/// `arg`, 2 signals scene `arg` removing item `item`.
fn script(parents: [u32; ITEMS], steps: &[(u32, u32, u32)]) -> Script {
    let mut s = Script {
        parents,
        steps: steps.len() as u32,
        ..Script::default()
    };
    for (i, &(op, arg, item)) in steps.iter().enumerate() {
        s.op[i] = op;
        s.arg[i] = arg;
        s.item[i] = item;
    }
    s
}

/// Every parent assignment (NULL or either scene for each item) with every
/// single call, then every pair of calls, on the all-scenes world.
fn grid() -> impl Iterator<Item = Script> {
    let calls: Vec<(u32, u32, u32)> = (0..ITEMS as u32)
        .map(|i| (0, i, 0))
        .chain((0..=2).map(|s| (1, s, 0)))
        .chain((0..=2).flat_map(|s| (0..ITEMS as u32).map(move |i| (2, s, i))))
        .collect();
    let mut out = Vec::new();
    for a in 0..3 {
        for b in 0..3 {
            for c in 0..3 {
                let parents = [a, b, c];
                out.push(script(parents, &[]));
                for &call in &calls {
                    out.push(script(parents, &[call]));
                }
            }
        }
    }
    for &first in &calls {
        for &second in &calls {
            out.push(script([1, 2, 0], &[first, second]));
        }
    }
    out.into_iter()
}

#[test]
fn every_call_matches_c() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// Each planted mutant of the originals differs from them on some call of
/// the grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_signals_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_scene_signals_mutant_probe(index, &script) != 0 }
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
    fn random_scripts_match_c(
        parents in prop::array::uniform3(0u32..3),
        steps in prop::collection::vec((0u32..3, 0u32..3, 0u32..3), 0..=STEPS),
    ) {
        let script = script(parents, &steps);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
