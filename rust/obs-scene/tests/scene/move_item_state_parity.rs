//! Tier 3: the verbatim C `move_active_child()` and
//! `obs_sceneitem_move_hotkeys()` against the Rust exports
//! `obs_scene_move_active_child_run()` and `obs_sceneitem_move_hotkeys_run()`,
//! on the same real-layout scenes, item and sources and through the
//! production adapter and the same recording stand-ins for the active-child
//! calls, the hotkey pair calls, the name, `init_hotkeys()` and the array
//! release. The call logs (every argument as an index into the world) and the
//! item's final pair are compared field by field, over a grid of every pair
//! of scenes (NULL included), shared and NULL sources, active counts of
//! -1, 0, 1 and 2, and every set of saved arrays, plus a proptest. No
//! intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::move_item_state::{
    obs_scene_move_active_child_run, obs_sceneitem_move_hotkeys_run,
};
use proptest::prelude::*;

type MoveFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
type HotkeysFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const SCENES: usize = 3;
const NONE: u8 = 0xff;

/// `struct smis_script` of `oracle/scene_move_item_state.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    entry: u8,
    from: u8,
    to: u8,
    scene_source: [u8; SCENES],
    item_source: u8,
    active_refs: i8,
    pair: u8,
    saved: u8,
}

unsafe extern "C" {
    fn oracle_scene_move_item_state_probe(
        moved: MoveFn,
        hotkeys: HotkeysFn,
        script: *const Script,
    ) -> u32;
    fn oracle_scene_move_item_state_mutants() -> u32;
    fn oracle_scene_move_item_state_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, item and sources, live
    // for the call; the stand-ins touch only them.
    unsafe {
        oracle_scene_move_item_state_probe(
            obs_scene_move_active_child_run,
            obs_sceneitem_move_hotkeys_run,
            script,
        )
    }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_move_item_state_mutant_probe(index, script) }
}

/// The scenes' sources: their own, one shared by two scenes, one NULL.
const SCENE_SOURCES: &[[u8; SCENES]] = &[[0, 1, 2], [0, 0, 2], [0, NONE, 2]];
const SCENE_ARGS: &[u8] = &[0, 1, 2, NONE];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for &scene_source in SCENE_SOURCES {
        for &item_source in &[3u8, 0, NONE] {
            for &from in SCENE_ARGS {
                for &to in SCENE_ARGS {
                    for active_refs in -1i8..=2 {
                        scripts.push(Script {
                            entry: 0,
                            from,
                            to,
                            scene_source,
                            item_source,
                            active_refs,
                            pair: 7,
                            saved: 0,
                        });
                    }
                }
            }
            for &parent in &[0u8, 1, 2] {
                for saved in 0..4 {
                    for &pair in &[7u8, 0] {
                        scripts.push(Script {
                            entry: 1,
                            from: parent,
                            to: NONE,
                            scene_source,
                            item_source,
                            active_refs: 1,
                            pair,
                            saved,
                        });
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
        SCENE_SOURCES.len() * 3 * (4 * 4 * 4 + 3 * 4 * 2)
    );
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the originals differs from them on some script
/// of the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_move_item_state_mutants() };
    assert!(mutants >= 12);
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
        entry in 0u8..2,
        from in 0u8..4,
        to in 0u8..4,
        scene_source in proptest::array::uniform3(0u8..6),
        item_source in 0u8..6,
        active_refs in -2i8..4,
        pair in any::<u8>(),
        saved in 0u8..4,
    ) {
        // 3 stands for a NULL scene, 5 for a NULL source; the hotkey entry
        // always has a parent.
        let pick = |v: u8, none: u8| if v == none { NONE } else { v };
        let from = if entry == 1 { from % 3 } else { pick(from, 3) };
        let script = Script {
            entry,
            from,
            to: pick(to, 3),
            scene_source: scene_source.map(|s| pick(s, 5)),
            item_source: pick(item_source, 5),
            active_refs,
            pair,
            saved,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
