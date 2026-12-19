//! Tier 3: the verbatim C `render_item_texture()` (with `render_effect()`
//! and `render_technique_name()`) against the Rust export
//! `obs_scene_item_texture_run()`, on the same real-layout scene item and
//! through the production adapter and the same recording stand-ins for the
//! texrender texture, the debug marker, the texture size, `obs->video`'s
//! effects and point sampler, the effect parameters (present per effect as
//! the script says), the sampler, vec2 and float setters (values as bits),
//! the blend state, a stand-in blend table whose every field differs, the
//! blend function and operation, the technique loop (passes as the script
//! says) and `obs_source_draw()`. The call logs (each call with its
//! arguments, the marker and the blend depth at it, in order) are compared
//! field by field, over a grid of effect and technique ids (in and outside
//! their enums), both flags, parameter sets, texture sizes (0 included),
//! multipliers (NaN, -0.0 and infinity included), blend rows and pass
//! counts, and a proptest. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_item_texture::obs_scene_item_texture_run;
use proptest::prelude::*;

type DrawFn = unsafe extern "C" fn(*mut c_void, i32, bool, bool, i32, f32, i32);

/// `struct sit_script` of `oracle/scene_item_texture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    width: u32,
    height: u32,
    effect: i32,
    technique: i32,
    multiplier: f32,
    blend_row: i32,
    params: u32,
    passes: u32,
    has_texture: bool,
    point_sampler: bool,
    base_dimension: bool,
}

unsafe extern "C" {
    fn oracle_scene_item_texture_probe(actual: DrawFn, script: *const Script) -> u32;
    fn oracle_scene_item_texture_mutants() -> u32;
    fn oracle_scene_item_texture_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item, core and stand-in
    // objects, live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_item_texture_probe(obs_scene_item_texture_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_item_texture_mutant_probe(index, script) }
}

/// Every effect has these names: none, all, image and multiplier only,
/// base_dimension_i only, base_dimension only.
const NAME_SETS: [u32; 5] = [0b0000, 0b1111, 0b1001, 0b0100, 0b0010];

/// The same names for every effect slot.
fn every_effect(names: u32) -> u32 {
    (0..5).fold(0, |acc, slot| acc | (names << (slot * 4)))
}

const SIZES: [(u32, u32); 3] = [(64, 32), (0, 7), (1, 1)];
const MULTIPLIERS: [f32; 5] = [1.0, 2.5, -0.0, f32::INFINITY, f32::NAN];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    let mut n = 0usize;
    for effect in -1..=5 {
        for technique in -1..=8 {
            for flags in 0..4u8 {
                for names in NAME_SETS {
                    for (width, height) in SIZES {
                        scripts.push(Script {
                            width,
                            height,
                            effect,
                            technique,
                            multiplier: MULTIPLIERS[n % MULTIPLIERS.len()],
                            blend_row: (n % 7) as i32,
                            params: every_effect(names),
                            passes: (n % 3) as u32,
                            has_texture: true,
                            point_sampler: flags & 1 != 0,
                            base_dimension: flags & 2 != 0,
                        });
                        n += 1;
                    }
                }
            }
        }
    }
    // No texture: nothing but the read.
    for flags in 0..4u8 {
        scripts.push(Script {
            width: 8,
            height: 8,
            effect: 2,
            technique: 4,
            multiplier: 1.0,
            blend_row: 3,
            params: every_effect(0b1111),
            passes: 1,
            has_texture: false,
            point_sampler: flags & 1 != 0,
            base_dimension: flags & 2 != 0,
        });
    }
    // Names on one effect only, so the effect picked matters.
    for effect in 0..5 {
        for slot in 0..5 {
            scripts.push(Script {
                width: 16,
                height: 9,
                effect,
                technique: 0,
                multiplier: 0.5,
                blend_row: 0,
                params: 0b1111 << (slot * 4),
                passes: 1,
                has_texture: true,
                point_sampler: true,
                base_dimension: true,
            });
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(scripts.len(), 7 * 10 * 4 * 5 * 3 + 4 + 25);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_item_texture_mutants() };
    assert!(mutants >= 19);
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
        width: u32,
        height: u32,
        effect in -2i32..7,
        technique in -2i32..10,
        multiplier: f32,
        blend_row in 0i32..7,
        params in 0u32..(1 << 20),
        passes in 0u32..4,
        has_texture: bool,
        point_sampler: bool,
        base_dimension: bool,
    ) {
        let script = Script {
            width, height, effect, technique, multiplier, blend_row, params, passes,
            has_texture, point_sampler, base_dimension,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
