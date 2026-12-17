//! Tier 3: the verbatim C `resize_scene()` and `resize_group()` against the
//! Rust exports `obs_scene_resize()` and `obs_scene_resize_group()`, on the
//! same real-layout scene, source and items and through the production
//! adapter and the same recording stand-ins for `scene_store_size()`,
//! `size_from_absolute()` and `update_item_transform()` (which recomputes the
//! item's transforms from its fields). The call logs (each call with its
//! item and the position or value it got, in order; then every item's
//! position, resize flag and defer count and the scene's size, all as float
//! bits) are compared field by field. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_resize::{obs_scene_resize, obs_scene_resize_group};
use proptest::prelude::*;

type SceneFn = unsafe extern "C" fn(*mut c_void);
type GroupFn = unsafe extern "C" fn(*mut c_void, bool);

const ITEMS: usize = 5;

/// `struct rs_script` of `oracle/scene_resize.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    count: u32,
    relative: u32,
    entry: u32,
    defer: i32,
    bounds_type: i32,
    scene_resize: bool,
    centred: bool,
    pos: [[f32; 2]; ITEMS],
    scale: [[f32; 2]; ITEMS],
    shear: [f32; ITEMS],
    cx: u32,
    cy: u32,
}

unsafe extern "C" {
    fn oracle_scene_resize_probe(scene: SceneFn, group: GroupFn, script: *const Script) -> u32;
    fn oracle_scene_resize_mutants() -> u32;
    fn oracle_scene_resize_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, source and items it
    // passes, all live and linked for the call; the stand-ins touch only
    // them.
    unsafe { oracle_scene_resize_probe(obs_scene_resize, obs_scene_resize_group, script) }
}

/// Positions with fractions, a group away from the origin, scales over and
/// under 1 and a small shear.
fn base(count: u32) -> Script {
    Script {
        count,
        entry: 1,
        pos: [
            [700.25, 400.5],
            [1000.0, 600.75],
            [-35.5, 812.125],
            [260.375, -18.0],
            [50.5, 60.25],
        ],
        scale: [[1.0, 1.0], [0.5, 2.0], [1.25, 0.75], [3.0, 1.0], [1.5, 2.0]],
        shear: [0.0, 0.0, 0.125, -0.25, 0.0],
        cx: 33,
        cy: 21,
        ..Script::default()
    }
}

/// Both entries; 0 to 4 children; every relative mask of the first two
/// children and the group (the others follow the second); defer counts -1
/// to 2; bounds types 0 to 2; a scene size change or not; centred or not.
fn grid() -> impl Iterator<Item = Script> {
    (0..2u32).flat_map(|entry| {
        (0..5u32).flat_map(move |count| {
            (0..8u32).flat_map(move |mask| {
                (-1..3i32).flat_map(move |defer| {
                    (0..3i32).flat_map(move |bounds_type| {
                        [false, true].into_iter().flat_map(move |scene_resize| {
                            [false, true].into_iter().map(move |centred| {
                                let relative = (mask & 1)
                                    | if mask & 2 != 0 { 0b1110 } else { 0 }
                                    | if mask & 4 != 0 { 0b1_0000 } else { 0 };
                                Script {
                                    entry,
                                    relative,
                                    defer,
                                    bounds_type,
                                    scene_resize,
                                    centred,
                                    ..base(count)
                                }
                            })
                        })
                    })
                })
            })
        })
    })
}

#[test]
fn every_call_matches_c() {
    let mut cases = 0;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 3840);
}

/// Each planted mutant of the original differs from it on some call of the
/// grid.
#[test]
fn planted_mutants_are_caught() {
    // SAFETY: reads a constant.
    let count = unsafe { oracle_scene_resize_mutants() };
    assert_eq!(count, 16);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                let result = unsafe { oracle_scene_resize_mutant_probe(index, &script) };
                result & 1 != 0
            }),
            "mutant {index} survived"
        );
    }
}

fn coordinate() -> impl Strategy<Value = f32> {
    -5000.0f32..5000.0
}

fn scale() -> impl Strategy<Value = f32> {
    prop_oneof![0.01f32..8.0, -8.0f32..-0.01]
}

prop_compose! {
    fn script()(
        count in 0..5u32,
        relative in 0..32u32,
        entry in 0..2u32,
        defer in -2..3i32,
        bounds_type in 0..9i32,
        scene_resize: bool,
        centred: bool,
        pos in prop::array::uniform5(prop::array::uniform2(coordinate())),
        scale in prop::array::uniform5(prop::array::uniform2(scale())),
        shear in prop::array::uniform5(-1.0f32..1.0),
        cx in 0..5000u32,
        cy in 0..5000u32,
    ) -> Script {
        Script {
            count, relative, entry, defer, bounds_type, scene_resize, centred, pos, scale, shear, cx,
            cy,
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(1024)))]

    #[test]
    fn random_scenes_match_c(script in script()) {
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
