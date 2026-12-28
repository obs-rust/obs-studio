//! Tier 3: the extracted item transform update, over real headers, against the
//! verbatim original and the real production adapter.
//!
//! Each case builds one item and one scene, runs the same call through the C
//! unit and through the Rust shims, and compares the whole item, the scene's
//! last size, the returned value and a log of every call that left either side.
//! The three private canvas seams are the oracle library's own providers, which
//! convert the item against its parent's size; the source size reads, the
//! scene's size and `signal_parent()` are stand-ins that count the calls and
//! answer from the case, so both sides see the same one.
//!
//! Intentional difference: no signal for an item that left its scene since
//! the lock was free (#7738), which none of these calls does.
use core::ffi::{c_long, c_void};
use obs_scene::ffi::item_transform_update::{
    calc_cx, calc_cy, item_needs_transform_update, scene_size_changed, update_item_transform,
};
use proptest::prelude::*;

/// `struct oracle_update_case`: one probe's item fields, scene and call.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Case {
    crop: [i32; 4],
    bounds_crop: [i32; 4],
    pos: [f32; 2],
    scale: [f32; 2],
    bounds: [f32; 2],
    last_width: u32,
    last_height: u32,
    source_width: u32,
    source_height: u32,
    bounds_type: i32,
    bounds_align: u32,
    align: u32,
    absolute_coordinates: bool,
    crop_to_bounds: bool,
    is_scene: bool,
    rot: f32,
    defer: c_long,
    update_transform: bool,
    has_parent: bool,
    scene_width: u32,
    scene_height: u32,
    scene_last_width: u32,
    scene_last_height: u32,
    size_arg: u32,
    flag: bool,
    update_tex: bool,
    op: u8,
}

/// `struct oracle_update_rust`: the shims the probe calls, as C calls them.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Rust {
    update_item_transform: unsafe extern "C" fn(*mut c_void, bool),
    item_needs_transform_update: unsafe extern "C" fn(*mut c_void, bool) -> bool,
    calc_cx: unsafe extern "C" fn(*const c_void, u32) -> u32,
    calc_cy: unsafe extern "C" fn(*const c_void, u32) -> u32,
    scene_size_changed: unsafe extern "C" fn(*mut c_void) -> bool,
}

unsafe extern "C" {
    fn oracle_scene_item_transform_update_probe(case: *const Case, rust: *const Rust) -> u32;
}

/// The five entry points of the unit.
const UPDATE: u8 = 0;
const NEEDS_UPDATE: u8 = 1;
const CX: u8 = 2;
const CY: u8 = 3;
const SCENE: u8 = 4;

impl Case {
    /// A plain relative item: no crop, no bounds, no rotation, a parent, a
    /// source of 1280x720 and a scene of the same size.
    fn new(op: u8) -> Self {
        Self {
            crop: [0; 4],
            bounds_crop: [0; 4],
            pos: [0.0, 0.0],
            scale: [1.0, 1.0],
            bounds: [640.0, 480.0],
            last_width: 1920,
            last_height: 1080,
            source_width: 1280,
            source_height: 720,
            bounds_type: 0,
            bounds_align: 0,
            align: 0,
            absolute_coordinates: false,
            crop_to_bounds: false,
            is_scene: false,
            rot: 0.0,
            defer: 0,
            update_transform: false,
            has_parent: true,
            scene_width: 1280,
            scene_height: 720,
            scene_last_width: 1280,
            scene_last_height: 720,
            size_arg: 1920,
            flag: false,
            update_tex: true,
            op,
        }
    }
}

/// Runs one case through both and fails at the first field that differs.
fn check(case: Case) {
    let rust = Rust {
        update_item_transform,
        item_needs_transform_update,
        calc_cx,
        calc_cy,
        scene_size_changed,
    };
    // SAFETY: both pointers are live locals for the duration of the call, and
    // the probe only borrows them.
    let step =
        unsafe { oracle_scene_item_transform_update_probe(&raw const case, &raw const rust) };
    assert_eq!(
        step, 0,
        "step {step} (1 item, 2 scene, 3 result, 4 call log): {case:?}"
    );
}

#[test]
fn every_entry_point_agrees_on_a_plain_item() {
    for op in [UPDATE, NEEDS_UPDATE, CX, CY, SCENE] {
        check(Case::new(op));
    }
}

#[test]
fn a_deferred_item_returns_before_reading_anything() {
    for op in [UPDATE, NEEDS_UPDATE] {
        for defer in [c_long::MIN, -1, 0, 1, 2, c_long::MAX] {
            for update_transform in [false, true] {
                for update_tex in [false, true] {
                    let mut case = Case::new(op);
                    case.defer = defer;
                    case.update_transform = update_transform;
                    case.update_tex = update_tex;
                    check(case);
                }
            }
        }
    }
}

#[test]
fn update_tex_clears_the_flag_and_a_redraw_keeps_it() {
    for update_tex in [false, true] {
        for update_transform in [false, true] {
            let mut case = Case::new(UPDATE);
            case.update_tex = update_tex;
            case.update_transform = update_transform;
            check(case);
        }
    }
}

#[test]
fn absolute_coordinates_skip_the_conversions() {
    for absolute_coordinates in [false, true] {
        for has_parent in [false, true] {
            for op in [UPDATE, NEEDS_UPDATE] {
                let mut case = Case::new(op);
                case.absolute_coordinates = absolute_coordinates;
                case.has_parent = has_parent;
                case.pos = [320.0, -240.0];
                case.bounds = [800.0, 600.0];
                case.scale = [1.5, 0.5];
                check(case);
            }
        }
    }
}

#[test]
fn every_bounds_type_places_and_crops() {
    for bounds_type in 0..7 {
        for bounds_align in [0u32, 1, 2, 4, 8, 3, 12, 15] {
            for align in [0u32, 1, 2, 4, 8, 3, 12, 15] {
                for crop_to_bounds in [false, true] {
                    let mut case = Case::new(UPDATE);
                    case.bounds_type = bounds_type;
                    case.bounds_align = bounds_align;
                    case.align = align;
                    case.crop_to_bounds = crop_to_bounds;
                    case.crop = [8, 16, 24, 32];
                    case.bounds = [512.0, 288.0];
                    check(case);
                }
            }
        }
    }
}

#[test]
fn a_flipped_scale_truncates_through_int32() {
    for scale in [[-1.0f32, -1.0], [-0.5, 2.5], [0.0, 0.0], [-3.75, 1.0]] {
        for last in [[1920u32, 1080], [0, 0]] {
            for crop in [[0i32; 4], [3, 5, 7, 11]] {
                let mut case = Case::new(UPDATE);
                case.scale = scale;
                case.last_width = last[0];
                case.last_height = last[1];
                case.crop = crop;
                check(case);
            }
        }
    }
}

#[test]
fn a_nested_scene_rescales_its_crop_only_when_redrawing() {
    for is_scene in [false, true] {
        for update_tex in [false, true] {
            for last in [[1920u32, 1080], [1280, 0], [0, 720]] {
                for crop in [[10i32, 20, 30, 40], [0; 4]] {
                    let mut case = Case::new(UPDATE);
                    case.is_scene = is_scene;
                    case.update_tex = update_tex;
                    case.last_width = last[0];
                    case.last_height = last[1];
                    case.crop = crop;
                    case.source_width = 640;
                    case.source_height = 360;
                    check(case);
                }
            }
        }
    }
}

#[test]
fn rotation_reaches_both_matrices() {
    for rot in [0.0f32, 45.0, 90.0, -30.5, 359.75, -0.0] {
        for bounds_type in [0, 1, 5] {
            let mut case = Case::new(UPDATE);
            case.rot = rot;
            case.bounds_type = bounds_type;
            check(case);
        }
    }
}

#[test]
fn needs_update_reads_the_source_size_only_for_a_clear_flag() {
    for update_transform in [false, true] {
        for scene_size_changed in [false, true] {
            for source in [[1920u32, 1080], [1920, 720], [1280, 1080], [0, 0]] {
                let mut case = Case::new(NEEDS_UPDATE);
                case.update_transform = update_transform;
                case.flag = scene_size_changed;
                case.last_width = 1920;
                case.last_height = 1080;
                case.source_width = source[0];
                case.source_height = source[1];
                check(case);
            }
        }
    }
}

#[test]
fn cropped_size_of_the_edges() {
    for op in [CX, CY] {
        for size_arg in [0u32, 1, 2, 1920, u32::MAX] {
            for crop in [
                [0i32; 4],
                [1, 1, 1, 1],
                [-5, -5, -5, -5],
                [2000, 2000, 2000, 2000],
                [i32::MIN, 0, i32::MAX, 0],
            ] {
                for bounds_crop in [[0i32; 4], [4, 8, 16, 32], [-1, -2, -3, -4]] {
                    let mut case = Case::new(op);
                    case.size_arg = size_arg;
                    case.crop = crop;
                    case.bounds_crop = bounds_crop;
                    check(case);
                }
            }
        }
    }
}

/// The bounds crop only when the placed box overflows the bounds, which a
/// bounds aspect that does not match the canvas makes happen: ScaleOuter,
/// ScaleToWidth and ScaleToHeight each fill one dimension exactly and can
/// overflow the other. `every_bounds_type_places_and_crops()` keeps a 16:9
/// bounds on a 16:9 scene, which fits exactly and never sets the crop.
#[test]
fn a_mismatched_bounds_aspect_crops_the_overflow() {
    for bounds_type in 1..7 {
        for crop_to_bounds in [false, true] {
            for bounds in [[640.0f32, 640.0], [100.0, 900.0], [2000.0, 200.0]] {
                for scale in [[1.0f32, 1.0], [-1.0, -1.0], [-0.5, 2.0]] {
                    for bounds_align in [0u32, 1, 2, 4, 8, 3, 12, 15] {
                        let mut case = Case::new(UPDATE);
                        case.bounds_type = bounds_type;
                        case.crop_to_bounds = crop_to_bounds;
                        case.bounds = bounds;
                        case.scale = scale;
                        case.bounds_align = bounds_align;
                        case.crop = [8, 16, 24, 32];
                        check(case);
                    }
                }
            }
        }
    }
}

#[test]
fn the_scene_stores_a_new_size_only_once() {
    for scene in [[1280u32, 720], [0, 0], [u32::MAX, u32::MAX]] {
        for last in [[1280u32, 720], [0, 0], [1280, 721], [u32::MAX, u32::MAX]] {
            let mut case = Case::new(SCENE);
            case.scene_width = scene[0];
            case.scene_height = scene[1];
            case.scene_last_width = last[0];
            case.scene_last_height = last[1];
            check(case);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn every_composition_matches_c(
        op in 0u8..5,
        bounds_type in 0i32..7,
        bounds_align in 0u32..16,
        align in 0u32..16,
        crop in prop::array::uniform4(-200i32..200),
        bounds_crop in prop::array::uniform4(-200i32..200),
        pos in prop::array::uniform2(-4000.0f32..4000.0),
        scale in prop::array::uniform2(-4.0f32..4.0),
        bounds in prop::array::uniform2(-4000.0f32..4000.0),
        rot in -720.0f32..720.0,
        defer in -3 as c_long..3,
        absolute_coordinates in any::<bool>(),
        crop_to_bounds in any::<bool>(),
        is_scene in any::<bool>(),
        update_tex in any::<bool>(),
        has_parent in any::<bool>(),
        last in prop::array::uniform2(0u32..4000),
        source in prop::array::uniform2(0u32..4000),
        // A zero canvas would divide by zero in the item's scale conversion;
        // a zero-sized scene is the scene size probe's own case.
        scene in prop::array::uniform2(1u32..4000),
        scene_last in prop::array::uniform2(0u32..4000),
        size_arg in 0u32..4000,
        flag in any::<bool>(),
        update_transform in any::<bool>(),
    ) {
        check(Case {
            crop,
            bounds_crop,
            pos,
            scale,
            bounds,
            last_width: last[0],
            last_height: last[1],
            source_width: source[0],
            source_height: source[1],
            bounds_type,
            bounds_align,
            align,
            absolute_coordinates,
            crop_to_bounds,
            is_scene,
            rot,
            defer,
            update_transform,
            has_parent,
            scene_width: scene[0],
            scene_height: scene[1],
            scene_last_width: scene_last[0],
            scene_last_height: scene_last[1],
            size_arg,
            flag,
            update_tex,
            op,
        });
    }
}
