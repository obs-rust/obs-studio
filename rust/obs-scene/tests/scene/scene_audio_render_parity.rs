//! Tier 3: the verbatim C `scene_audio_render()` against the Rust export
//! `obs_scene_audio_render_run()`, on the same real-layout scene, items and
//! child sources (each item's source and its show and hide transitions,
//! either may be missing) and through the production adapter and the same
//! recording stand-ins for the scene's audio mutex, the items' `visible`
//! reads (flipped after each read on a flickering item, so the count and
//! order of the reads show), `scene_transition_active()`, the children's
//! pending, timestamp and mix calls, `process_all_audio_actions()`,
//! `apply_scene_item_volume()` (filling the buffer with the item's mark) and
//! `obs_scene_audio_mix_planes()` (the output and input planes, the window,
//! the buffer's mark and the duplicated flag). The call logs (each call with
//! its arguments and the audio lock at it, in order; then the return value
//! and `ts_out`) are compared field by field, over a grid of one, two and
//! three item scenes of every item kind, larger scenes across the batch
//! boundary, the mixers, channels and rates, and a proptest. No intentional
//! differences.
use core::ffi::c_void;
use obs_scene::ffi::audio_render::obs_scene_audio_render_run;
use proptest::prelude::*;

type RenderFn = unsafe extern "C" fn(
    *mut c_void,
    *mut c_void,
    *mut u64,
    *mut c_void,
    u32,
    usize,
    usize,
) -> bool;

const ITEMS: usize = 70;
const NONE: u8 = 0xff;
const TS_COUNT: u8 = 8;

const F_VISIBLE: u8 = 0x01;
const F_SHOW_SET: u8 = 0x02;
const F_SHOW_ACTIVE: u8 = 0x04;
const F_HIDE_SET: u8 = 0x08;
const F_HIDE_ACTIVE: u8 = 0x10;
const F_VOLUME: u8 = 0x20;
const F_PENDING: u8 = 0x40;
const F_DUPLICATED: u8 = 0x80;
const F2_SHOW_PENDING: u8 = 0x01;
const F2_HIDE_PENDING: u8 = 0x02;
const F2_FLICKER: u8 = 0x04;

/// `struct sar_script` of `oracle/scene_audio_render.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Script {
    chain: [u8; ITEMS],
    flags: [u8; ITEMS],
    flags2: [u8; ITEMS],
    ts: [[u8; 3]; ITEMS],
    mixers: u32,
    channels: u32,
    sample_rate: u32,
}

unsafe extern "C" {
    fn oracle_scene_audio_render_probe(actual: RenderFn, script: *const Script) -> u32;
    fn oracle_scene_audio_render_mutants() -> u32;
    fn oracle_scene_audio_render_mutant_probe(index: u32, script: *const Script) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle owns the real-layout scene, items, children,
    // output and context it passes, live for the call; the stand-ins touch
    // only them.
    unsafe { oracle_scene_audio_render_probe(obs_scene_audio_render_run, script) }
}

fn mutant_probe(index: u32, script: &Script) -> u32 {
    // SAFETY: as `probe`, with the oracle's own mutant on both sides.
    unsafe { oracle_scene_audio_render_mutant_probe(index, script) }
}

/// One item: its flags, flags2 and source, show and hide timestamps.
type Kind = (u8, u8, [u8; 3]);

/// Item kinds: visible, hidden, pending, each transition running or not
/// (and missing), a volume action, duplicated audio, flickering visibility,
/// and timestamps of none, the tick, later, past the tick, earlier.
const KINDS: &[Kind] = &[
    (F_VISIBLE, 0, [1, 0, 0]),
    (F_VISIBLE, 0, [2, 0, 0]),
    (F_VISIBLE, 0, [3, 0, 0]),
    (0, 0, [4, 0, 0]),
    (F_VISIBLE | F_PENDING, 0, [1, 0, 0]),
    (F_VISIBLE, 0, [0, 0, 0]),
    (F_VISIBLE | F_SHOW_SET | F_SHOW_ACTIVE, 0, [1, 2, 0]),
    (F_VISIBLE | F_SHOW_SET, 0, [1, 4, 0]),
    (
        F_VISIBLE | F_SHOW_SET | F_SHOW_ACTIVE,
        F2_SHOW_PENDING,
        [1, 1, 0],
    ),
    (F_HIDE_SET | F_HIDE_ACTIVE, 0, [1, 0, 2]),
    (F_HIDE_SET, 0, [1, 0, 1]),
    (F_HIDE_SET | F_HIDE_ACTIVE, F2_HIDE_PENDING, [1, 0, 4]),
    (F_VISIBLE | F_HIDE_SET | F_HIDE_ACTIVE, 0, [5, 0, 6]),
    (F_VISIBLE | F_VOLUME, 0, [1, 0, 0]),
    (F_VOLUME, 0, [2, 0, 0]),
    (F_VISIBLE | F_DUPLICATED, 0, [1, 0, 0]),
    (
        F_VISIBLE | F_SHOW_SET | F_SHOW_ACTIVE | F_HIDE_SET,
        F2_FLICKER,
        [1, 2, 3],
    ),
    (F_HIDE_SET | F_HIDE_ACTIVE, F2_FLICKER, [2, 0, 1]),
    (F_VISIBLE | F_PENDING | F_VOLUME, 0, [7, 0, 0]),
    (F_VISIBLE, 0, [7, 0, 0]),
];

/// (mixers, channels, rate)
const OUTPUTS: &[(u32, u32, u32)] = &[
    (0x3f, 8, 48_000),
    (0x25, 2, 44_100),
    (0x01, 1, 48_000),
    (0, 2, 48_000),
];

fn empty(output: (u32, u32, u32)) -> Script {
    Script {
        chain: [NONE; ITEMS],
        flags: [0; ITEMS],
        flags2: [0; ITEMS],
        ts: [[0; 3]; ITEMS],
        mixers: output.0,
        channels: output.1,
        sample_rate: output.2,
    }
}

fn scene(kinds: &[Kind], order: &[u8], output: (u32, u32, u32)) -> Script {
    let mut s = empty(output);
    for (i, &(flags, flags2, ts)) in kinds.iter().enumerate() {
        s.flags[i] = flags;
        s.flags2[i] = flags2;
        s.ts[i] = ts;
    }
    s.chain[..order.len()].copy_from_slice(order);
    s
}

/// Scenes of `n` items of rotating kinds, in list order or reversed.
fn large(n: usize, shift: usize, reversed: bool, output: (u32, u32, u32)) -> Script {
    let kinds: Vec<Kind> = (0..n)
        .map(|i| KINDS[(i * 7 + shift) % KINDS.len()])
        .collect();
    let mut order: Vec<u8> = (0..n as u8).collect();
    if reversed {
        order.reverse();
    }
    scene(&kinds, &order, output)
}

fn grid() -> Vec<Script> {
    let mut scripts = Vec::new();
    for &output in OUTPUTS {
        scripts.push(scene(&[], &[], output));
        for a in KINDS {
            scripts.push(scene(&[*a], &[0], output));
            for b in KINDS {
                scripts.push(scene(&[*a, *b], &[0, 1], output));
            }
        }
    }
    // three items, the main output only
    for a in KINDS {
        for b in KINDS.iter().step_by(2) {
            for c in KINDS.iter().step_by(3) {
                scripts.push(scene(&[*a, *b, *c], &[2, 0, 1], OUTPUTS[0]));
            }
        }
    }
    // across the batch boundary: 33, 64, 65 and 70 items
    for n in [33, 63, 64, 65, ITEMS] {
        for shift in 0..KINDS.len() {
            for reversed in [false, true] {
                scripts.push(large(n, shift, reversed, OUTPUTS[shift % OUTPUTS.len()]));
            }
        }
    }
    // the earliest timestamp in the second batch only
    for &output in OUTPUTS {
        let mut kinds = vec![KINDS[1]; ITEMS];
        kinds[66] = KINDS[0];
        let order: Vec<u8> = (0..ITEMS as u8).collect();
        scripts.push(scene(&kinds, &order, output));
    }
    scripts
}

#[test]
fn grid_matches_the_original() {
    let scripts = grid();
    for script in &scripts {
        assert_eq!(probe(script), 0, "{script:?}");
    }
}

/// Every planted mutant of the original differs from it on some script of
/// the grid, so the probe would catch the same change in the port.
#[test]
fn grid_catches_every_mutant() {
    // SAFETY: no arguments.
    let mutants = unsafe { oracle_scene_audio_render_mutants() };
    assert!(mutants >= 17);
    let scripts = grid();
    for index in 0..mutants {
        assert!(
            scripts.iter().any(|s| mutant_probe(index, s) & 1 != 0),
            "mutant {index} is not caught"
        );
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    (
        any::<u8>(),
        0u8..32,
        [0..TS_COUNT, 0..TS_COUNT, 0..TS_COUNT],
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    #[test]
    fn random_scripts_match_the_original(
        kinds in proptest::collection::vec(kind(), 0..=ITEMS),
        mixers in 0u32..64,
        channels in 0u32..=8,
        rate in proptest::sample::select(vec![0u32, 8_000, 44_100, 48_000, 96_000]),
        reversed: bool,
    ) {
        let mut order: Vec<u8> = (0..kinds.len() as u8).collect();
        if reversed {
            order.reverse();
        }
        let script = scene(&kinds, &order, (mixers, channels, rate));
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
