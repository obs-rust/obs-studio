//! Tier 3: the verbatim C `scene_video_render()` against the Rust export
//! `obs_scene_video_render_run()`, on the same real-layout scene, items and
//! hide transitions and through the production adapter and the same
//! recording stand-ins for the scene's video mutex, `scene_size_changed()`,
//! `update_transforms_and_prune_sources()` (which prunes the script's
//! removed items into the release list), the three blend state calls, the
//! items' `user_visible` reads, `scene_transition_active()`,
//! `render_item()` and `obs_sceneitem_release()`. The call logs (each call
//! with its item or flag, the video lock and the blend depth at it, in
//! order; then the scene's list) are compared field by field, over a grid
//! of item orders, visible, hide transition and removed sets, a group's
//! scene or not and the scene size flag, and a proptest. No intentional
//! differences.
use core::ffi::c_void;
use obs_scene::ffi::video_render::obs_scene_video_render_run;
use proptest::prelude::*;

type RenderFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

const ITEMS: usize = 6;
const NONE: u8 = 0xff;

/// `struct svr_script` of `oracle/scene_video_render.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chain: [u8; ITEMS],
    visible: u32,
    hide_active: u32,
    removed: u32,
    is_group: bool,
    size_changed: bool,
}

unsafe extern "C" {
    fn oracle_scene_video_render_probe(actual: RenderFn, script: *const Script) -> u32;
    fn oracle_scene_video_render_mutants() -> u32;
    fn oracle_scene_video_render_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, items and transitions
    // and the release list storage it passes, live for the call; the
    // stand-ins touch only them.
    unsafe { oracle_scene_video_render_probe(obs_scene_video_render_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_video_render_mutant_probe(index, script) }
}

/// Item orders: empty, one, in order, shuffled, all six.
const ORDERS: &[&[u8]] = &[&[], &[0], &[0, 1, 2], &[2, 0, 1], &[5, 3, 1, 0, 2, 4]];

fn script(
    order: &[u8],
    visible: u32,
    hide_active: u32,
    removed: u32,
    is_group: bool,
    size_changed: bool,
) -> Script {
    let mut chain = [NONE; ITEMS];
    chain[..order.len()].copy_from_slice(order);
    Script {
        chain,
        visible,
        hide_active,
        removed,
        is_group,
        size_changed,
    }
}

const SETS: [u32; 8] = [
    0, 0b00_0001, 0b00_0010, 0b00_0101, 0b01_1010, 0b10_0100, 0b11_0011, 0b11_1111,
];

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for order in ORDERS {
        for visible in SETS {
            for hide_active in SETS {
                for removed in SETS {
                    for is_group in [false, true] {
                        for size_changed in [false, true] {
                            scripts.push(script(
                                order,
                                visible,
                                hide_active,
                                removed,
                                is_group,
                                size_changed,
                            ));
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
    assert_eq!(scripts.len(), ORDERS.len() * SETS.len().pow(3) * 4);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_video_render_mutants() };
    assert!(mutants >= 13);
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
        order in proptest::sample::subsequence((0u8..ITEMS as u8).collect::<Vec<_>>(), 0..=ITEMS)
            .prop_shuffle(),
        visible in 0u32..64,
        hide_active in 0u32..64,
        removed in 0u32..64,
        is_group: bool,
        size_changed: bool,
    ) {
        let script = script(&order, visible, hide_active, removed, is_group, size_changed);
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
