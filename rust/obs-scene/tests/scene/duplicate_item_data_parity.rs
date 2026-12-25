//! Tier 3: the unchanged `duplicate_item_data()` of
//! `libobs/obs-scenes-duplicate-item-data.c.h` against the Rust export
//! `obs_scene_item_data_copy_run()`, on the same real-layout items, scenes
//! and scene sources and through the production adapter and the same
//! recording stand-ins for the visibility, the transition name, duplicate,
//! setter and release, the hotkey pair save, load and rename, the array
//! release, the crop and lock setters and `obs_data_apply()`. The call
//! traces and every field the copy writes are compared over a grid (every
//! flag, both privacies, a move of the destination to the other scene
//! during the copy, refused transition copies, NULL hotkey arrays, extreme
//! ids and values among them negative zero, infinities and NaN) and a
//! proptest. One intentional difference (#7783): the adapter's reference to
//! the source item's transition, taken under the lock, is checked apart
//! from the trace (bit 2 of a probe).
use core::ffi::c_void;
use obs_scene::ffi::duplicate_item_data::obs_scene_item_data_copy_run;
use proptest::prelude::*;

type CopyFn = unsafe extern "C" fn(*mut c_void, *mut c_void, bool, bool);

/// `struct sdid_script` of `oracle/scene_duplicate_item_data.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    dst_id: i64,
    src_id: i64,
    pos: [f32; 2],
    rot: f32,
    scale: [f32; 2],
    align: u32,
    show_duration: u32,
    hide_duration: u32,
    crop: [i32; 4],
    user_visible: u8,
    has_show: u8,
    has_hide: u8,
    refuse_copy: u8,
    defer: u8,
    hotkeys: u8,
    private_scene: u8,
    reparent: u8,
    locked: u8,
    selected: u8,
    saves: u8,
    pad: [u8; 5],
}

unsafe extern "C" {
    fn oracle_scene_duplicate_item_data_probe(actual: CopyFn, script: *const Script) -> u32;
    fn oracle_scene_duplicate_item_data_mutants() -> u32;
    fn oracle_scene_duplicate_item_data_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout items, scenes and sources, live
    // for the call; the stand-ins touch only them.
    unsafe { oracle_scene_duplicate_item_data_probe(obs_scene_item_data_copy_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_duplicate_item_data_mutant_probe(index, script) }
}

fn base() -> Script {
    Script {
        dst_id: 7,
        src_id: 3,
        pos: [123.0, 45.0],
        rot: 33.0,
        scale: [1.5, 0.75],
        align: 9,
        show_duration: 250,
        hide_duration: 750,
        crop: [1, 2, 3, 4],
        user_visible: 1,
        has_show: 1,
        has_hide: 1,
        refuse_copy: 0,
        defer: 0,
        hotkeys: 0,
        private_scene: 0,
        reparent: 0,
        locked: 0,
        selected: 0,
        saves: 3,
        pad: [0; 5],
    }
}

/// Values apart from the base: negative zero, infinities, NaN, extreme ids.
fn odd(s: &mut Script) {
    s.dst_id = i64::MIN;
    s.src_id = i64::MAX;
    s.pos = [-0.0, f32::NAN];
    s.rot = f32::INFINITY;
    s.scale = [f32::NEG_INFINITY, 0.0];
    s.align = u32::MAX;
    s.show_duration = 0;
    s.hide_duration = u32::MAX;
    s.crop = [i32::MIN, -1, 0, i32::MAX];
}

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for bits in 0u32..(1 << 9) {
        let flag = |n: u32| u8::from(bits & (1 << n) != 0);
        for transitions in 0u8..4 {
            for values in 0..2 {
                let mut s = base();
                if values == 1 {
                    odd(&mut s);
                }
                s.user_visible = flag(0);
                s.defer = flag(1);
                s.hotkeys = flag(2);
                s.private_scene = flag(3);
                s.reparent = flag(4);
                s.locked = flag(5);
                s.selected = flag(6);
                s.saves = (bits >> 7) as u8 & 3;
                s.has_show = transitions & 1;
                s.has_hide = transitions >> 1;
                s.refuse_copy = transitions ^ u8::from(values == 1);
                scripts.push(s);
            }
        }
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    assert_eq!(scripts.len(), 512 * 4 * 2);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_duplicate_item_data_mutants() };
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
        dst_id in any::<i64>(),
        src_id in any::<i64>(),
        pos in proptest::array::uniform2(any::<f32>()),
        rot in any::<f32>(),
        scale in proptest::array::uniform2(any::<f32>()),
        align in any::<u32>(),
        show_duration in any::<u32>(),
        hide_duration in any::<u32>(),
        crop in proptest::array::uniform4(any::<i32>()),
        flags in any::<u16>(),
        refuse_copy in 0u8..4,
        saves in 0u8..4,
    ) {
        let flag = |n: u32| u8::from(flags & (1 << n) != 0);
        let script = Script {
            dst_id, src_id, pos, rot, scale, align, show_duration, hide_duration, crop,
            user_visible: flag(0),
            has_show: flag(1),
            has_hide: flag(2),
            refuse_copy,
            defer: flag(3),
            hotkeys: flag(4),
            private_scene: flag(5),
            reparent: flag(6),
            locked: flag(7),
            selected: flag(8),
            saves,
            pad: [0; 5],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
