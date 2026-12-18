//! Tier 3: the verbatim C `scene_video_tick()` against the Rust export
//! `obs_scene_video_tick()`, on the same real-layout scene and items and
//! through the production adapter and the same recording stand-ins for the
//! scene's two mutexes, `gs_texrender_reset()`, `obs_source_active()` and
//! `apply_scene_item_audio_actions()`. The call logs (each call with which
//! mutex, texrender, source or item and the buffer, time and rate it got,
//! in order; then the scene's list and every item's texrender) are compared
//! field by field, over a grid of item lists, texrenders, the active flag
//! and a relink of the list or a swap of the texrenders on each lock event,
//! and a proptest. No intentional differences.
use core::ffi::c_void;
use obs_scene::ffi::scene_video_tick::obs_scene_video_tick;
use proptest::prelude::*;

type TickFn = unsafe extern "C" fn(*mut c_void, f32);

const ITEMS: usize = 5;
const NONE: u8 = 0xff;

/// The lock events of `enum svt_event` of `oracle/scene_video_tick.c`: none,
/// video lock, video unlock, audio lock, audio unlock.
const EVENTS: u32 = 5;

/// `struct svt_script` of `oracle/scene_video_tick.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chain: [u8; ITEMS],
    texrenders: u32,
    active: bool,
    relink_event: u32,
    relink: [u8; ITEMS],
    swap_event: u32,
    swap_texrenders: u32,
}

unsafe extern "C" {
    fn oracle_scene_video_tick_probe(actual: TickFn, script: *const Script) -> u32;
    fn oracle_scene_video_tick_mutants() -> u32;
    fn oracle_scene_video_tick_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn chain(items: &[u8]) -> [u8; ITEMS] {
    let mut c = [NONE; ITEMS];
    c[..items.len()].copy_from_slice(items);
    c
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene and items it passes,
    // live for the call; the stand-ins touch only them.
    unsafe { oracle_scene_video_tick_probe(obs_scene_video_tick, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_video_tick_mutant_probe(index, script) }
}

/// The lists the grid starts from and relinks to.
fn chains() -> Vec<[u8; ITEMS]> {
    [
        &[][..],
        &[0],
        &[0, 1],
        &[2, 0, 1],
        &[3, 4],
        &[4, 1, 0, 2, 3],
    ]
    .iter()
    .map(|c| chain(c))
    .collect()
}

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for start in chains() {
        for texrenders in [0, 0b00001, 0b00110, 0b11011, 0b11111] {
            for active in [false, true] {
                for relink_event in 0..EVENTS {
                    for relink in chains() {
                        for (swap_event, swap_texrenders) in
                            [(0, 0), (1, 0b10101), (2, 0), (3, 0b01010), (4, 0b11111)]
                        {
                            scripts.push(Script {
                                chain: start,
                                texrenders,
                                active,
                                relink_event,
                                relink,
                                swap_event,
                                swap_texrenders,
                            });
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
    assert_eq!(scripts.len(), 6 * 5 * 2 * 5 * 6 * 5);
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_video_tick_mutants() };
    assert!(mutants >= 14);
    let scripts = grid();
    for index in 0..mutants {
        assert!(
            scripts.iter().any(|s| mutant_probe(index, s) & 1 != 0),
            "mutant {index} is not caught"
        );
    }
}

fn arb_chain() -> impl Strategy<Value = [u8; ITEMS]> {
    Just((0..ITEMS as u8).collect::<Vec<u8>>())
        .prop_shuffle()
        .prop_flat_map(|items| (0..=ITEMS).prop_map(move |n| chain(&items[..n])))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    #[test]
    fn random_scripts_match_the_original(
        start in arb_chain(),
        texrenders in 0u32..32,
        active: bool,
        relink_event in 0..EVENTS,
        relink in arb_chain(),
        swap_event in 0..EVENTS,
        swap_texrenders in 0u32..32,
    ) {
        let script = Script { chain: start, texrenders, active, relink_event, relink, swap_event, swap_texrenders };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
