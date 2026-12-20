//! Tier 3: the verbatim C `obs_sceneitem_remove_internal()` against the Rust
//! export `obs_sceneitem_remove_internal_run()`, on the same real-layout
//! scenes and items and through the production adapter and the same
//! recording stand-ins for `obs_sceneitem_select()` (which logs the
//! `item_deselect` it would send), `obs_sceneitem_set_visibility()`,
//! `detach_sceneitem()` (the real unlink), `signal_item_remove()` and
//! `obs_sceneitem_set_transition()`. The call logs (each call with its
//! arguments and the item's whole state at it; then every item's state and
//! both scenes' lists) are compared field by field, over every list
//! position, scene or group's scene, and item state (removed, selected,
//! visible, show and hide transitions), and a proptest. No intentional
//! differences.
use core::ffi::c_void;
use obs_scene::ffi::item_remove_internal::obs_sceneitem_remove_internal_run;
use proptest::prelude::*;

type UnlinkFn = unsafe extern "C" fn(*mut c_void);

const ITEMS: u8 = 4;

/// `struct srmi_script` of `oracle/sceneitem_remove_internal.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    count: u8,
    at: u8,
    group: u8,
    removed: u8,
    selected: u8,
    visible: u8,
    show: u8,
    hide: u8,
}

unsafe extern "C" {
    fn oracle_sceneitem_remove_internal_probe(actual: UnlinkFn, script: *const Script) -> u32;
    fn oracle_sceneitem_remove_internal_mutants() -> u32;
    fn oracle_sceneitem_remove_internal_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes and items it passes,
    // live for the call; the stand-ins touch only them.
    unsafe { oracle_sceneitem_remove_internal_probe(obs_sceneitem_remove_internal_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_sceneitem_remove_internal_mutant_probe(index, script) }
}

/// Every list length and position, scene or group's scene, and item state.
fn grid() -> Vec<Script> {
    let mut out = Vec::new();
    for count in 1..=ITEMS {
        for at in 0..count {
            for group in 0..2 {
                for flags in 0..32u8 {
                    out.push(Script {
                        count,
                        at,
                        group,
                        removed: flags & 1,
                        selected: (flags >> 1) & 1,
                        visible: (flags >> 2) & 1,
                        show: (flags >> 3) & 1,
                        hide: (flags >> 4) & 1,
                    });
                }
            }
        }
    }
    out
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    // 10 positions, 2 scenes, 32 item states.
    assert_eq!(scripts.len(), 640);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_sceneitem_remove_internal_mutants() };
    assert!(mutants >= 16);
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
    fn random_items_match_the_original(
        count in 1..=ITEMS,
        at_seed in 0..ITEMS,
        group in 0u8..2,
        removed in 0u8..2,
        selected in 0u8..2,
        visible in 0u8..2,
        show in 0u8..2,
        hide in 0u8..2,
    ) {
        let script = Script { count, at: at_seed % count, group, removed, selected, visible, show, hide };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
