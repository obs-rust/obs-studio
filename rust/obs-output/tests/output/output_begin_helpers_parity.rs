//! Tier 3 (#6713): the verbatim C `pair_encoders()` and
//! `calculate_batch_size()`, on the C decisions, against the Rust exports
//! `obs_output_begin_helpers_pair()` and `_batch_size()`, through the
//! production adapter, over the same real-layout output and up to four
//! encoders. The oracle records every `init_mutex` lock and unlock (with the
//! encoder's `active` and `paired_encoders` at the unlock), the first video
//! encoder lookup, every weak reference, the video info and encoder getter
//! reads and the log line (each with the batch size field as it sees it),
//! then every encoder's pairings. Every encoder's pairing state holds decoys
//! outside its lock, so a read before the lock or a push after the unlock
//! shows. The grid has no encoder in two slots (one `init_mutex` locked
//! twice deadlocks the C) and no frame rate or sample rate of 0 (the
//! decisions' own intentional differences, see `output_begin_parity`).
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_begin_helpers::{
    obs_output_begin_helpers_batch_size, obs_output_begin_helpers_pair,
};
use proptest::prelude::*;

type HelperFn = unsafe extern "C" fn(*mut c_void);

const ENCODERS: usize = 4;

/// `struct bh_script` of `oracle/output_begin_helpers.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    frame_size: [u64; ENCODERS],
    fps_num: u32,
    fps_den: u32,
    divisor: [u32; ENCODERS],
    sample_rate: [u32; ENCODERS],
    video: [i8; 10],
    audio: [i8; 6],
    active: [u8; ENCODERS],
    pre_paired: [u8; ENCODERS],
    batch: u8,
    pad: [u8; 7],
}

const LOG_MAX: usize = 40;
const OP_FIRST: i64 = 1;
const OP_LOCK: i64 = 2;
const OP_UNLOCK: i64 = 3;
const OP_WEAK: i64 = 4;
const OP_VIDEO_INFO: i64 = 5;
const OP_DIVISOR: i64 = 6;
const OP_RATE: i64 = 7;
const OP_FRAME: i64 = 8;
const OP_LOG: i64 = 9;
const OP_RESULT: i64 = 10;
const OP_ENCODER: i64 = 11;
const OP_PUSH: i64 = 12;

unsafe extern "C" {
    fn oracle_output_begin_helpers_probe(
        pair: HelperFn,
        batch: HelperFn,
        script: *const Script,
    ) -> u32;
    fn oracle_output_begin_helpers_mutants() -> u32;
    fn oracle_output_begin_helpers_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_begin_helpers_script_size() -> usize;
    fn oracle_output_begin_helpers_log(
        actual: Option<HelperFn>,
        script: *const Script,
        out: *mut [[i64; 7]; LOG_MAX],
    ) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the output and encoders itself; the exports
    // run through the adapter on this thread, on stand-in locks.
    unsafe {
        oracle_output_begin_helpers_probe(
            obs_output_begin_helpers_pair,
            obs_output_begin_helpers_batch_size,
            script,
        )
    }
}

fn log(actual: Option<HelperFn>, script: &Script) -> Vec<[i64; 7]> {
    let mut out = [[0i64; 7]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_output_begin_helpers_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// The encoder slot layouts (video, audio), encoder indexes; -1 for NULL.
const LAYOUTS: [([i8; 10], [i8; 6]); 7] = [
    // One video, one audio.
    (
        [0, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, -1, -1, -1, -1, -1],
    ),
    // One video, three audio.
    (
        [0, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, 2, -1, -1, -1, 3],
    ),
    // Two video (first in slot 2), one audio.
    (
        [-1, -1, 0, -1, -1, 1, -1, -1, -1, -1],
        [-1, -1, -1, 2, -1, -1],
    ),
    // Two video, two audio.
    (
        [-1, 3, -1, -1, -1, -1, -1, -1, -1, 2],
        [-1, 0, -1, -1, 1, -1],
    ),
    // Audio only.
    (
        [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, -1, 0, -1, -1, -1],
    ),
    // Video only.
    (
        [-1, -1, -1, -1, 2, -1, -1, -1, -1, -1],
        [-1, -1, -1, -1, -1, -1],
    ),
    // Nothing.
    ([-1; 10], [-1; 6]),
];

fn base() -> Script {
    Script {
        frame_size: [1024, 1024, 960, 2048],
        fps_num: 30,
        fps_den: 1,
        divisor: [1, 2, 3, 1],
        sample_rate: [48_000, 44_100, 48_000, 96_000],
        ..Script::default()
    }
}

/// Pair: every layout, every active flag and pre-existing pairing of the
/// four encoders. Batch size: every layout over four frame rates.
fn grid() -> impl Iterator<Item = Script> {
    let pair = LAYOUTS.into_iter().flat_map(|(video, audio)| {
        (0..256usize).map(move |states| {
            let mut s = base();
            s.video = video;
            s.audio = audio;
            for e in 0..ENCODERS {
                s.active[e] = u8::from(states & (1 << e) != 0);
                s.pre_paired[e] = u8::from(states & (1 << (e + ENCODERS)) != 0);
            }
            s
        })
    });
    let batch = LAYOUTS.into_iter().flat_map(|(video, audio)| {
        [(30, 1), (60, 1), (30_000, 1001), (24, 1)]
            .into_iter()
            .map(move |(fps_num, fps_den)| {
                let mut s = base();
                s.video = video;
                s.audio = audio;
                s.fps_num = fps_num;
                s.fps_den = fps_den;
                s.batch = 1;
                s
            })
    });
    pair.chain(batch)
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: a size query.
    let size = unsafe { oracle_output_begin_helpers_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn exports_match_the_originals_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 7 * 256 + 7 * 4);
}

/// A pairing, as the probe sees it: the video lock around the audio locks,
/// the weak references under both locks, every pairing mutual.
#[test]
fn pair_is_what_the_probe_sees() {
    let mut s = base();
    s.video = LAYOUTS[1].0;
    s.audio = LAYOUTS[1].1;
    let original = log(None, &s);
    assert_eq!(original, log(Some(obs_output_begin_helpers_pair), &s));
    let ops: Vec<(i64, i64, i64)> = original.iter().map(|e| (e[0], e[1], e[2])).collect();
    let mut expected = vec![(OP_FIRST, 0, 0), (OP_LOCK, 0, 0)];
    for audio in 1..=3 {
        // The push records (encoder, the weak reference's encoder).
        expected.extend([
            (OP_LOCK, audio, 1),
            (OP_WEAK, audio, 2),
            (OP_WEAK, 0, 2),
            (OP_PUSH, 0, audio),
            (OP_PUSH, audio, 0),
            (OP_UNLOCK, audio, 1),
        ]);
    }
    expected.extend([(OP_UNLOCK, 0, 0), (OP_RESULT, 0, 77)]);
    assert_eq!(&ops[..22], expected);
    // Every push under both locks.
    for push in original.iter().filter(|e| e[0] == OP_PUSH) {
        assert_eq!(push[3], 2, "{push:?}");
    }
    // The video encoder's unlock: inactive, three pairings, the last one
    // encoder 3.
    assert_eq!(original[20][3..6], [0, 3, 3]);
    // Every encoder: its decoy untouched (5), pairings as expected.
    let encoders: Vec<_> = original[22..].to_vec();
    assert_eq!(encoders.len(), ENCODERS);
    for (i, e) in encoders.iter().enumerate() {
        assert_eq!(e[0], OP_ENCODER);
        assert_eq!(e[1], i64::try_from(i).expect("index"));
        assert_eq!(e[6], 5, "decoy");
    }
    assert_eq!(encoders[0][4], 3);
    for e in &encoders[1..] {
        assert_eq!(e[4], 1);
    }
}

/// A batch size, as the probe sees it: the field zeroed before the video
/// info, then the getters, then the log line with the stored size.
#[test]
fn batch_size_is_what_the_probe_sees() {
    let mut s = base();
    s.video = LAYOUTS[2].0;
    s.audio = LAYOUTS[2].1;
    s.batch = 1;
    let original = log(None, &s);
    assert_eq!(original, log(Some(obs_output_begin_helpers_batch_size), &s));
    let ops: Vec<(i64, i64, i64)> = original.iter().map(|e| (e[0], e[1], e[2])).collect();
    // 30 fps with divisors 1 and 2 (33.3 and 66.7 ms), 48 kHz audio of 960
    // (20 ms): 4 + 2 + 6 packets in twice 66.7 ms.
    assert_eq!(
        &ops[..7],
        [
            (OP_VIDEO_INFO, 0, 0),
            (OP_DIVISOR, 0, 0),
            (OP_DIVISOR, 1, 0),
            (OP_RATE, 2, 0),
            (OP_FRAME, 2, 0),
            (OP_LOG, 400, original[5][2]),
            (OP_RESULT, 0, 12),
        ]
    );
    assert_eq!(original[5][3], 12, "the log line sees the stored size");
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_output_begin_helpers_mutants() };
    assert_eq!(mutants, 16);
    let scripts: Vec<Script> = grid().collect();
    for index in 0..mutants {
        let caught = scripts.iter().any(|script| {
            // SAFETY: the oracle runs the original and the mutant on its own
            // objects.
            let differs = unsafe { oracle_output_begin_helpers_mutant_probe(index, script) };
            differs & 1 != 0
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    /// Any slot layout of distinct encoders, any states and rates (non-zero
    /// frame and sample rates), pair or batch size.
    #[test]
    fn exports_match_the_originals(
        slots in Just((0..16i8).collect::<Vec<_>>()).prop_shuffle(),
        filled in 0u8..16,
        active in prop::array::uniform4(0u8..2),
        pre_paired in prop::array::uniform4(0u8..3),
        frame_size in prop::array::uniform4(1u64..1_000_000),
        divisor in prop::array::uniform4(1u32..1000),
        sample_rate in prop::array::uniform4(1u32..400_000),
        fps_num in 1u32..1_000_000,
        fps_den in 1u32..100_000,
        batch in any::<bool>(),
    ) {
        let mut s = Script {
            frame_size, fps_num, fps_den, divisor, sample_rate, active, pre_paired,
            ..Script::default()
        };
        s.video = [-1; 10];
        s.audio = [-1; 6];
        for (encoder, &slot) in slots.iter().take(ENCODERS).enumerate() {
            if filled & (1 << encoder) != 0 {
                let slot = usize::try_from(slot).expect("slot");
                let encoder = i8::try_from(encoder).expect("encoder");
                if slot < 10 {
                    s.video[slot] = encoder;
                } else {
                    s.audio[slot - 10] = encoder;
                }
            }
        }
        s.batch = u8::from(batch);
        prop_assert_eq!(probe(&s), 0, "{:?}", s);
    }
}
