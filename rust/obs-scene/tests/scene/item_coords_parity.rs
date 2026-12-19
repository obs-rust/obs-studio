//! Tier 3: the verbatim C scene item coordinate wrappers (on the C
//! conversions of `obs-scene-coords.c.h`) against the Rust exports
//! `obs_scene_item_coords_*`, on the same real-layout item and parent scene,
//! through the production adapter and the same recording stand-in for the
//! dimension read. The stand-in can rewrite the flags, the scale, the
//! `scale_ref` height and the input after it answers, and the input can be
//! the item's own position (the output too, or the item's own scale for
//! `item_canvas_scale()`), so the read order and the aliasing are compared as
//! well. The logs (each dimension read with its item, then the output and the
//! item's position and scale as bit patterns) are compared. No intentional
//! differences.
use core::ffi::c_void;

use obs_c_oracle::parity::cases;
use obs_graphics::ffi::vec2::vec2;
use obs_scene::ffi::item_coords::{
    obs_scene_item_coords_canvas_scale, obs_scene_item_coords_pos_from_absolute,
    obs_scene_item_coords_pos_to_absolute, obs_scene_item_coords_relative_scale,
    obs_scene_item_coords_size_from_absolute, obs_scene_item_coords_size_to_absolute,
};
use proptest::prelude::*;

type VecFn = unsafe extern "C" fn(*mut vec2, *const vec2, *const c_void);
type ScaleFn = unsafe extern "C" fn(*mut vec2, *const c_void);

/// `struct icrd_fns` of `oracle/item_coords.c`.
#[repr(C)]
struct Exports {
    pos_from: VecFn,
    pos_to: VecFn,
    size_from: VecFn,
    size_to: VecFn,
    canvas_scale: ScaleFn,
    relative_scale: VecFn,
}

static EXPORTS: Exports = Exports {
    pos_from: obs_scene_item_coords_pos_from_absolute,
    pos_to: obs_scene_item_coords_pos_to_absolute,
    size_from: obs_scene_item_coords_size_from_absolute,
    size_to: obs_scene_item_coords_size_to_absolute,
    canvas_scale: obs_scene_item_coords_canvas_scale,
    relative_scale: obs_scene_item_coords_relative_scale,
};

/// `struct icrd_script` of `oracle/item_coords.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    op: u8,
    parent: bool,
    parent_group: bool,
    is_group: bool,
    is_scene: bool,
    flip: bool,
    alias: bool,
    canvas_x: f32,
    canvas_y: f32,
    v_x: f32,
    v_y: f32,
    scale_x: f32,
    scale_y: f32,
    scale_ref_x: f32,
    scale_ref_y: f32,
}

const OPS: u8 = 6;

unsafe extern "C" {
    fn oracle_item_coords_probe(fns: *const Exports, script: *const Script) -> u32;
    fn oracle_item_coords_mutants() -> u32;
    fn oracle_item_coords_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item and scene it passes, on
    // this thread only; the dimension stand-in touches nothing else.
    unsafe { oracle_item_coords_probe(&EXPORTS, script) }
}

/// Every op on every flag combination, with and without the rewrite after
/// the dimension read and the aliased input, on canvases that make the nudge
/// and the axis matter (8x6, 1920x1080, 0x0, an odd 7x5 and a NaN width).
fn grid() -> impl Iterator<Item = Script> {
    (0..OPS).flat_map(|op| {
        (0..32u8).flat_map(move |flags| {
            (0..4u8).flat_map(move |extra| {
                [
                    (8.0, 6.0),
                    (1920.0, 1080.0),
                    (0.0, 0.0),
                    (7.0, 5.0),
                    (f32::NAN, 6.0),
                ]
                .into_iter()
                .map(move |(canvas_x, canvas_y)| Script {
                    op,
                    parent: flags & 1 != 0,
                    parent_group: flags & 2 != 0,
                    is_group: flags & 4 != 0,
                    is_scene: flags & 8 != 0,
                    flip: flags & 16 != 0,
                    alias: extra & 1 != 0,
                    canvas_x,
                    canvas_y,
                    v_x: if extra & 2 != 0 { 0.25 } else { 10.3 },
                    v_y: if extra & 2 != 0 { -0.75 } else { 9.0 },
                    scale_x: 3.0,
                    scale_y: 1.5,
                    scale_ref_x: 13.0,
                    scale_ref_y: 6.0,
                })
            })
        })
    })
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
    let count = unsafe { oracle_item_coords_mutants() };
    assert_eq!(count, 12);
    for index in 0..count {
        assert!(
            grid().any(|script| {
                // SAFETY: as in `probe`; the index is in range.
                unsafe { oracle_item_coords_mutant_probe(index, &script) != 0 }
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
    fn random_calls_match_c(
        op in 0..OPS,
        flags in any::<u8>(),
        canvas_x in any::<f32>(),
        canvas_y in any::<f32>(),
        v_x in any::<f32>(),
        v_y in any::<f32>(),
        scale_x in any::<f32>(),
        scale_y in any::<f32>(),
        scale_ref_x in any::<f32>(),
        scale_ref_y in any::<f32>(),
    ) {
        let script = Script {
            op,
            parent: flags & 1 != 0,
            parent_group: flags & 2 != 0,
            is_group: flags & 4 != 0,
            is_scene: flags & 8 != 0,
            flip: flags & 16 != 0,
            alias: flags & 32 != 0,
            canvas_x,
            canvas_y,
            v_x,
            v_y,
            scale_x,
            scale_y,
            scale_ref_x,
            scale_ref_y,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
