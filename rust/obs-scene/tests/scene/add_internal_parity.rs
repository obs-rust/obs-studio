//! Tier 3: the verbatim C `obs_scene_add_internal()` against the Rust export
//! `obs_scene_add_internal_run()`, reached through the production adapter's
//! static wrapper and its mutex context, on the same real-layout scenes,
//! items and sources and through the same recording stand-ins for the time,
//! the reference, the logs, the mutex, the active child, the release,
//! `obs_data_create()`, the name, the signal connect and the statics of
//! `obs-scene.c.h` the add uses (the lock calls also log the list as it
//! stands). The call logs, the answer, every field of the new item, the
//! scene's list and its id counter are compared field by field, over a grid
//! of every failure and option flag with every list shape and insert point,
//! given, zero and negative ids, NULL scenes and sources and every source
//! kind, plus a proptest.
//!
//! Intentional differences: the new item has a second reference, for the
//! caller (#7740), which the oracle takes off before the comparison; and an
//! insert point that is not in the scene when the lock is held is not used
//! (#7739), so the oracle gives the original none there.
use core::ffi::c_void;
use obs_scene::ffi::add_internal::obs_scene_add_internal_run;
use proptest::prelude::*;

type RunFn =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void, i64) -> *mut c_void;

const NONE: u8 = 0xff;
const FLAGS: u8 = 1 << 7;

/// `struct sai_script` of `oracle/scene_add_internal.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    scene: u8,
    source: u8,
    after: u8,
    seeded: u8,
    flags: u8,
    pad: [u8; 3],
    id: i64,
    id_counter: i64,
    now: u64,
}

unsafe extern "C" {
    fn oracle_scene_add_internal_probe(run: RunFn, script: *const Script) -> u32;
    fn oracle_scene_add_internal_mutants() -> u32;
    fn oracle_scene_add_internal_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn script(scene: u8, source: u8, seeded: u8, after: u8, flags: u8, id: i64) -> Script {
    Script {
        scene,
        source,
        after,
        seeded,
        flags,
        pad: [0; 3],
        id,
        id_counter: 9,
        now: 0x1234_5678_9abc,
    }
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scenes, items and sources,
    // live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_add_internal_probe(obs_scene_add_internal_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as in `probe`.
    unsafe { oracle_scene_add_internal_mutant_probe(index, script) }
}

/// Every flag set with every list shape and insert point and three ids, on
/// a scene and on NULL; then every source kind and NULL on both scenes.
fn grid() -> Vec<Script> {
    let mut out = Vec::new();
    for flags in 0..FLAGS {
        for seeded in 0..=3u8 {
            for after in core::iter::once(NONE).chain(0..seeded) {
                for id in [0, 42, -7] {
                    out.push(script(0, 2, seeded, after, flags, id));
                }
            }
        }
        out.push(script(NONE, 2, 0, NONE, flags, 0));
    }
    for scene in [0, 1, NONE] {
        for source in [0, 1, 2, 3, NONE] {
            for flags in [0, 1 << 4, 1 << 5, 1 << 6, 0x70] {
                out.push(script(scene, source, 2, NONE, flags, 0));
                out.push(script(scene, source, 2, 0, flags, 5));
            }
        }
    }
    out
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert!(scripts.len() > 4000);
    for s in &scripts {
        assert_eq!(probe(s), 0, "{s:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_add_internal_mutants() };
    assert!(mutants >= 20);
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
        scene in 0u8..3,
        source in 0u8..5,
        seeded in 0u8..4,
        after in 0u8..4,
        flags in 0u8..FLAGS,
        id in any::<i64>(),
        id_counter in any::<i64>().prop_map(|c| c / 2),
        now in any::<u64>(),
    ) {
        // 2 stands for a NULL scene, 4 for a NULL source, an `after` past
        // the seeded items for NULL.
        let s = Script {
            scene: if scene == 2 { NONE } else { scene },
            source: if source == 4 { NONE } else { source },
            after: if after < seeded { after } else { NONE },
            seeded,
            flags,
            pad: [0; 3],
            id,
            id_counter,
            now,
        };
        prop_assert_eq!(probe(&s), 0, "{:?}", s);
    }
}
