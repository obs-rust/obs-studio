//! Tier 3: the verbatim C `get_ungrouped_transform()`,
//! `remove_group_transform()` and `apply_group_transform()` against the Rust
//! exports `obs_scene_group_item_ungrouped_run()`,
//! `obs_scene_group_item_remove_run()` and `obs_scene_group_item_apply_run()`,
//! on the same real-layout item, group and parent scene and through the
//! production adapter and the same recording stand-ins for the four
//! coordinate conversions, `matrix4_inv()`, `obs_scene_group_transform()`
//! and `update_item_transform()`. The call logs (arguments as bit patterns)
//! and the final values are compared field by field over a grid (every
//! entry, relative and absolute items, with and without a parent or a group,
//! the coordinate flag flipped during the fold, several transforms and
//! values, among them negative zero, infinities and NaN) and a proptest. No
//! intentional differences.
use core::ffi::c_void;
use obs_graphics::ffi::vec2::vec2;
use obs_scene::ffi::group_item_transform::{
    obs_scene_group_item_apply_run, obs_scene_group_item_remove_run,
    obs_scene_group_item_ungrouped_run,
};
use proptest::prelude::*;

type UngroupedFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut vec2, *mut vec2, *mut f32);
type PairFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct sgit_script` of `oracle/scene_group_item_transform.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    pos: [f32; 2],
    scale: [f32; 2],
    rot: f32,
    group_rot: f32,
    draw: [f32; 16],
    entry: u8,
    absolute: u8,
    has_parent: u8,
    null_group: u8,
    flip: u8,
    pad: [u8; 3],
}

unsafe extern "C" {
    fn oracle_scene_group_item_transform_probe(
        ungrouped: UngroupedFn,
        remove: PairFn,
        apply: PairFn,
        script: *const Script,
    ) -> u32;
    fn oracle_scene_group_item_transform_mutants() -> u32;
    fn oracle_scene_group_item_transform_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item, group and scene, live for
    // the call; the stand-ins touch only them.
    unsafe {
        oracle_scene_group_item_transform_probe(
            obs_scene_group_item_ungrouped_run,
            obs_scene_group_item_remove_run,
            obs_scene_group_item_apply_run,
            script,
        )
    }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_group_item_transform_mutant_probe(index, script) }
}

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// A quarter turn, doubled, moved.
const TURNED: [f32; 16] = [
    0.0, 2.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 500.0, 100.0, 0.0, 1.0,
];

/// A singular one (zero scale).
const SINGULAR: [f32; 16] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 7.0, -3.0, 0.0, 1.0,
];

const VALUES: &[([f32; 2], [f32; 2], f32, f32)] = &[
    ([300.0, 200.0], [1.5, 0.75], 20.0, 90.0),
    ([-0.5, -0.25], [0.25, 0.125], -45.0, -30.0),
    ([0.0, -0.0], [-0.0, 0.0], -0.0, 0.0),
    (
        [f32::INFINITY, f32::NAN],
        [f32::NEG_INFINITY, 1.0],
        f32::NAN,
        f32::INFINITY,
    ),
];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for entry in 0..3u8 {
        for draw in [IDENTITY, TURNED, SINGULAR] {
            for &(pos, scale, rot, group_rot) in VALUES {
                for absolute in 0..2u8 {
                    for has_parent in 0..2u8 {
                        for null_group in 0..2u8 {
                            // Only the removal takes a NULL group.
                            if null_group == 1 && entry != 1 {
                                continue;
                            }
                            for flip in 0..2u8 {
                                scripts.push(Script {
                                    pos,
                                    scale,
                                    rot,
                                    group_rot,
                                    draw,
                                    entry,
                                    absolute,
                                    has_parent,
                                    null_group,
                                    flip,
                                    pad: [0; 3],
                                });
                            }
                        }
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
    assert_eq!(scripts.len(), 3 * VALUES.len() * 2 * 2 * (2 + 4 + 2));
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the originals differs from them on some script
/// of the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_group_item_transform_mutants() };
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
    fn random_scripts_match_the_original(
        pos in proptest::array::uniform2(any::<f32>()),
        scale in proptest::array::uniform2(any::<f32>()),
        rot in any::<f32>(),
        group_rot in any::<f32>(),
        draw in proptest::array::uniform16(-10.0f32..10.0),
        entry in 0u8..3,
        absolute in 0u8..2,
        has_parent in 0u8..2,
        null_group in 0u8..2,
        flip in 0u8..2,
    ) {
        let null_group = if entry == 1 { null_group } else { 0 };
        let script = Script {
            pos, scale, rot, group_rot, draw, entry, absolute, has_parent, null_group, flip,
            pad: [0; 3],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
