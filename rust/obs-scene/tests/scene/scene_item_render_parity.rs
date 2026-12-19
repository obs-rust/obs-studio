//! Tier 3: the verbatim C `render_item()` (with
//! `render_empty_item_transition()`) against the Rust export
//! `obs_scene_item_render_run()`, on the same real-layout scene item and
//! source and through the production adapter and the same recording
//! stand-ins for the debug marker and the source's name, the colour spaces
//! and formats, the texrender (format, destroy, create, begin, end), the
//! transitions' activity, the source's size (reads that may drift), the
//! clear, the projection and matrix calls (values as bits), the transition
//! size, the renders (which may clear the item's texrender), the texture
//! coordinate centring, linear sRGB and the texture draw with the plan's
//! values. The original runs the C render plan, the export the Rust one.
//! The call logs (each call with its arguments, the marker and matrix
//! depth, whether a texrender is begun and the linear sRGB state at it, in
//! order, then the texrender left on the item) are compared field by field
//! over a grid of texrender states, trigger sets, visibility and
//! transitions, sizes, spaces, draw transforms and flags, and a proptest.
//! No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_item_render::obs_scene_item_render_run;
use proptest::prelude::*;

type DrawFn = unsafe extern "C" fn(*mut c_void);

const F_HAS_TEXRENDER: u32 = 1 << 0;
const F_CREATE_OK: u32 = 1 << 1;
const F_BEGIN_OK: u32 = 1 << 2;
const F_USER_VISIBLE: u32 = 1 << 3;
const F_HAS_SHOW: u32 = 1 << 4;
const F_SHOW_ACTIVE: u32 = 1 << 5;
const F_HAS_HIDE: u32 = 1 << 6;
const F_HIDE_ACTIVE: u32 = 1 << 7;
const F_IS_GROUP: u32 = 1 << 8;
const F_HAS_SOURCE: u32 = 1 << 9;
const F_GRAPHICS: u32 = 1 << 10;
const F_NO_OBS: u32 = 1 << 11;
const F_LINEAR: u32 = 1 << 12;
const F_CLOBBER: u32 = 1 << 13;
const F_ALL: u32 = (1 << 14) - 1;

/// `OBS_SOURCE_TYPE_INPUT` and `OBS_SOURCE_TYPE_SCENE`.
const TYPE_INPUT: i32 = 0;
const TYPE_SCENE: i32 = 3;

/// `struct sir_script` of `oracle/scene_item_render.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    matrix: [f32; 16],
    scale_x: f32,
    scale_y: f32,
    sdr_white_level: f32,
    crop: [i32; 4],
    bounds_crop: [i32; 4],
    scale_filter: i32,
    blend_method: i32,
    blend_type: i32,
    current_space: i32,
    source_space: i32,
    texrender_format: i32,
    source_type: i32,
    width: u32,
    height: u32,
    drift: u32,
    flags: u32,
}

unsafe extern "C" {
    fn oracle_scene_item_render_probe(actual: DrawFn, script: *const Script) -> u32;
    fn oracle_scene_item_render_mutants() -> u32;
    fn oracle_scene_item_render_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout item, source, core and
    // stand-in objects, live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_item_render_probe(obs_scene_item_render_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_item_render_mutant_probe(index, script) }
}

const fn matrix(tx: f32, ty: f32, sx: f32, z: f32) -> [f32; 16] {
    [
        sx, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, z, 0.0, tx, ty, 0.0, 1.0,
    ]
}

/// Identity, a whole-pixel translation, a fractional one, a scale, and a
/// -0.0 off the translation (not centred).
const MATRICES: [[f32; 16]; 5] = [
    matrix(0.0, 0.0, 1.0, 1.0),
    matrix(12.0, -7.0, 1.0, 1.0),
    matrix(12.5, 3.0, 1.0, 1.0),
    matrix(4.0, 4.0, 2.0, 1.0),
    matrix(0.0, 0.0, 1.0, -0.0),
];

/// Current and source spaces: SDR into SDR, extended into SDR, SDR into
/// scRGB, scRGB into scRGB, and a space outside the enum.
const SPACES: [(i32, i32); 5] = [(0, 0), (0, 2), (3, 1), (3, 3), (0, 7)];

/// (crop, bounds crop, scale filter, blend method, blend type, source type,
/// group, output scale): none; a crop; a crop to nothing; a crop past the
/// size; Darken; sRGB off; Bicubic scaled up; a nested scene; a group; a
/// bounds crop with Area scaled down; a blend type outside the table.
type Triggers = ([i32; 4], [i32; 4], i32, i32, i32, i32, bool, (f32, f32));
const TRIGGERS: [Triggers; 11] = [
    ([0; 4], [0; 4], 0, 0, 0, TYPE_INPUT, false, (1.0, 1.0)),
    ([4, 2, 1, 3], [0; 4], 0, 0, 0, TYPE_INPUT, false, (1.0, 1.0)),
    (
        [32, 0, 32, 0],
        [0; 4],
        0,
        0,
        0,
        TYPE_INPUT,
        false,
        (1.0, 1.0),
    ),
    (
        [50, 0, 40, 0],
        [0; 4],
        0,
        0,
        0,
        TYPE_INPUT,
        false,
        (1.0, 1.0),
    ),
    ([0; 4], [0; 4], 0, 0, 6, TYPE_INPUT, false, (1.0, 1.0)),
    ([0; 4], [0; 4], 0, 1, 0, TYPE_INPUT, false, (1.0, 1.0)),
    ([0; 4], [0; 4], 2, 0, 0, TYPE_INPUT, false, (2.0, 2.0)),
    ([0; 4], [0; 4], 0, 0, 0, TYPE_SCENE, false, (1.0, 1.0)),
    ([0; 4], [0; 4], 0, 0, 0, TYPE_SCENE, true, (1.0, 1.0)),
    (
        [0; 4],
        [3, 1, 2, 5],
        5,
        0,
        0,
        TYPE_INPUT,
        false,
        (0.25, 0.5),
    ),
    ([0; 4], [0; 4], 0, 0, 42, TYPE_INPUT, false, (1.0, 1.0)),
];

/// Visibility and transitions: visible with none; visible with a running
/// show (and a running hide); visible with a stopped show; hidden with a
/// running hide (and a running show); hidden with a stopped hide; hidden
/// with neither; visible with a running hide only.
const VISIBILITY: [u32; 7] = [
    F_USER_VISIBLE,
    F_USER_VISIBLE | F_HAS_SHOW | F_SHOW_ACTIVE | F_HAS_HIDE | F_HIDE_ACTIVE,
    F_USER_VISIBLE | F_HAS_SHOW,
    F_HAS_HIDE | F_HIDE_ACTIVE | F_HAS_SHOW | F_SHOW_ACTIVE,
    F_HAS_HIDE,
    0,
    F_USER_VISIBLE | F_HAS_HIDE | F_HIDE_ACTIVE,
];

const SIZES: [(u32, u32); 3] = [(64, 32), (0, 32), (64, 0)];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    let mut n = 0u32;
    for texrender in 0..3 {
        for create_ok in [true, false] {
            for (
                crop,
                bounds_crop,
                scale_filter,
                blend_method,
                blend_type,
                source_type,
                group,
                scale,
            ) in TRIGGERS
            {
                for visibility in VISIBILITY {
                    for (width, height) in SIZES {
                        let (current_space, source_space) = SPACES[(n % 5) as usize];
                        let mut flags = visibility;
                        if texrender != 0 {
                            flags |= F_HAS_TEXRENDER;
                        }
                        if create_ok {
                            flags |= F_CREATE_OK;
                        }
                        if n % 13 != 4 {
                            flags |= F_BEGIN_OK;
                        }
                        if group {
                            flags |= F_IS_GROUP;
                        }
                        if n % 11 != 5 {
                            flags |= F_HAS_SOURCE;
                        }
                        match (n / 7) % 3 {
                            0 => flags |= F_GRAPHICS,
                            1 => flags |= F_NO_OBS,
                            _ => {}
                        }
                        if n % 2 == 1 {
                            flags |= F_LINEAR;
                        }
                        if n % 7 == 3 {
                            flags |= F_CLOBBER;
                        }
                        // The texrender there matches the source's format
                        // (100 + space, see the oracle) or not.
                        let texrender_format = if texrender == 1 {
                            100 + source_space
                        } else {
                            101 + source_space
                        };
                        scripts.push(Script {
                            matrix: MATRICES[((n / 2) % 5) as usize],
                            scale_x: scale.0,
                            scale_y: scale.1,
                            sdr_white_level: [300.0, 203.0, 0.0][((n / 3) % 3) as usize],
                            crop,
                            bounds_crop,
                            scale_filter,
                            blend_method,
                            blend_type,
                            current_space,
                            source_space,
                            texrender_format,
                            source_type,
                            width,
                            height,
                            drift: (n / 3) % 2,
                            flags,
                        });
                        n += 1;
                    }
                }
            }
        }
    }
    scripts.extend(fallback_scripts());
    scripts
}

/// No core graphics and no core: the SDR white level's fallback shows in
/// the multiplier of SDR drawn into scRGB through a texrender.
fn fallback_scripts() -> Vec<Script> {
    let mut scripts = Vec::new();
    for extra in [F_NO_OBS, 0] {
        scripts.push(Script {
            matrix: MATRICES[0],
            scale_x: 1.0,
            scale_y: 1.0,
            sdr_white_level: 203.0,
            crop: [1, 0, 0, 0],
            bounds_crop: [0; 4],
            scale_filter: 0,
            blend_method: 0,
            blend_type: 0,
            current_space: 3,
            source_space: 0,
            texrender_format: 100,
            source_type: TYPE_INPUT,
            width: 16,
            height: 9,
            drift: 0,
            flags: F_HAS_TEXRENDER
                | F_CREATE_OK
                | F_BEGIN_OK
                | F_USER_VISIBLE
                | F_HAS_SOURCE
                | extra,
        });
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(scripts.len(), 3 * 2 * 11 * 7 * 3 + 2);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_item_render_mutants() };
    assert!(mutants >= 29);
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
        matrix in prop::array::uniform16(prop_oneof![
            Just(0.0f32), Just(1.0f32), Just(-0.0f32), Just(2.5f32), -100.0f32..100.0
        ]),
        scale_x in prop_oneof![Just(1.0f32), 0.1f32..3.0],
        scale_y in prop_oneof![Just(1.0f32), 0.1f32..3.0],
        sdr_white_level: f32,
        crop in prop::array::uniform4(-4i32..40),
        bounds_crop in prop::array::uniform4(-4i32..40),
        scale_filter in -1i32..7,
        blend_method in -1i32..3,
        blend_type in -1i32..8,
        current_space in -1i32..5,
        source_space in -1i32..5,
        texrender_format in 99i32..106,
        source_type in 0i32..5,
        width in 0u32..100,
        height in 0u32..100,
        drift in 0u32..3,
        flags in 0u32..=F_ALL,
    ) {
        let script = Script {
            matrix, scale_x, scale_y, sdr_white_level, crop, bounds_crop, scale_filter,
            blend_method, blend_type, current_space, source_space, texrender_format,
            source_type, width, height, drift, flags,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
