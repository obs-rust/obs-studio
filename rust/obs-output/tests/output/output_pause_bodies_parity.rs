//! Tier 3 (#6710): the verbatim C `obs_encoded_output_pause()` and
//! `obs_raw_output_pause()`, on the C decisions, against the Rust exports
//! `obs_output_pause_bodies_encoded()` and `_raw()`, through the production
//! adapter, over the same real-layout output and up to four encoders. The
//! oracle records every pause mutex lock and unlock (with the record's
//! fields and the encoder's `paused` at the unlock), the first video encoder
//! lookup and each clock read, then the result and every record. Every
//! record holds decoys outside its lock, so a read before the lock or a
//! write after the unlock shows. The grid has no encoder in two slots and
//! no frame interval of 0 (the decisions' own intentional differences, see
//! `output_pause_parity`).
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_output::ffi::output_pause_bodies::{
    obs_output_pause_bodies_encoded, obs_output_pause_bodies_raw,
};
use proptest::prelude::*;

type BodyFn = unsafe extern "C" fn(*mut c_void, bool) -> bool;

const ENCODERS: usize = 4;
const RECORDS: usize = ENCODERS + 1;
const OUTPUT: usize = ENCODERS;
const INTERVAL: u64 = 33_333_333;

/// `struct pb_script` of `oracle/output_pause_bodies.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    last: [u64; RECORDS],
    start: [u64; RECORDS],
    end: [u64; RECORDS],
    offset: [u64; RECORDS],
    interval: u64,
    now: u64,
    video: [i8; 10],
    audio: [i8; 6],
    paused: [u8; ENCODERS],
    raw: u8,
    pause: u8,
    pad: [u8; 2],
}

const LOG_MAX: usize = 32;
const OP_LOCK: i64 = 1;
const OP_UNLOCK: i64 = 2;
const OP_FIRST: i64 = 3;
const OP_NOW: i64 = 4;
const OP_RESULT: i64 = 5;

unsafe extern "C" {
    fn oracle_output_pause_bodies_probe(encoded: BodyFn, raw: BodyFn, script: *const Script)
    -> u32;
    fn oracle_output_pause_bodies_mutants() -> u32;
    fn oracle_output_pause_bodies_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_output_pause_bodies_script_size() -> usize;
    fn oracle_output_pause_bodies_log(
        actual: Option<BodyFn>,
        script: *const Script,
        out: *mut [[i64; 7]; LOG_MAX],
    ) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the output and encoders itself; the exports
    // run through the adapter on this thread, on stand-in locks.
    unsafe {
        oracle_output_pause_bodies_probe(
            obs_output_pause_bodies_encoded,
            obs_output_pause_bodies_raw,
            script,
        )
    }
}

fn log(actual: Option<BodyFn>, script: &Script) -> Vec<[i64; 7]> {
    let mut out = [[0i64; 7]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_output_pause_bodies_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// The encoder slot layouts (video, audio), encoder indexes; -1 for NULL.
const LAYOUTS: [([i8; 10], [i8; 6]); 6] = [
    (
        [0, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, -1, -1, -1, -1, -1],
    ),
    (
        [0, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, 2, -1, -1, -1, -1],
    ),
    (
        [-1, -1, 0, -1, -1, 1, -1, -1, -1, -1],
        [-1, -1, -1, 2, -1, -1],
    ),
    (
        [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, -1, -1, -1, -1, -1],
    ),
    (
        [0, -1, -1, -1, -1, -1, -1, -1, -1, -1],
        [1, 2, -1, -1, -1, 3],
    ),
    (
        [-1, 3, -1, -1, -1, -1, -1, -1, -1, 2],
        [-1, -1, -1, -1, -1, -1],
    ),
];

/// (ts_start, ts_end): no pause; started; started and ended; ended only.
const STATES: [(u64, u64); 4] = [
    (0, 0),
    (5 * INTERVAL, 0),
    (5 * INTERVAL, 8 * INTERVAL),
    (0, 3),
];

fn base(now: u64, interval: u64) -> Script {
    let mut s = Script {
        interval,
        now,
        ..Script::default()
    };
    for r in 0..RECORDS {
        let r64 = u64::try_from(r).expect("record");
        s.last[r] = 9 * INTERVAL + r64 * 1000;
        s.offset[r] = 100 + r64;
    }
    s
}

/// Encoded: every layout, every record state of the four encoders, pause
/// and unpause, two clocks. Raw: every output record state, pause and
/// unpause, three clocks and two intervals.
fn grid() -> impl Iterator<Item = Script> {
    let encoded = LAYOUTS.into_iter().flat_map(|(video, audio)| {
        (0..256usize).flat_map(move |states| {
            [true, false].into_iter().flat_map(move |pause| {
                [10 * INTERVAL + 5, 12 * INTERVAL]
                    .into_iter()
                    .map(move |now| {
                        let mut s = base(now, INTERVAL);
                        s.video = video;
                        s.audio = audio;
                        for e in 0..ENCODERS {
                            let (start, end) = STATES[(states >> (2 * e)) & 3];
                            s.start[e] = start;
                            s.end[e] = end;
                            s.paused[e] = u8::from(start != 0);
                        }
                        s.pause = u8::from(pause);
                        s
                    })
            })
        })
    });
    let raw = STATES.into_iter().flat_map(|(start, end)| {
        [true, false].into_iter().flat_map(move |pause| {
            [10 * INTERVAL + 5, 12 * INTERVAL, 3]
                .into_iter()
                .flat_map(move |now| {
                    [INTERVAL, 16_666_667].into_iter().map(move |interval| {
                        let mut s = base(now, interval);
                        s.video = [-1; 10];
                        s.audio = [-1; 6];
                        s.start[OUTPUT] = start;
                        s.end[OUTPUT] = end;
                        s.raw = 1;
                        s.pause = u8::from(pause);
                        s
                    })
                })
        })
    });
    encoded.chain(raw)
}

#[test]
fn script_layout_matches_c() {
    // SAFETY: a size query.
    let size = unsafe { oracle_output_pause_bodies_script_size() };
    assert_eq!(size, size_of::<Script>());
}

#[test]
fn exports_match_the_originals_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 6 * 256 * 2 * 2 + 4 * 2 * 3 * 2);
}

/// An encoded pause, as the probe sees it: the locks in slot order, the
/// lookup and the clock under them, the unlocks in reverse with every
/// record started at the same time.
#[test]
fn encoded_pause_is_what_the_probe_sees() {
    let mut s = base(10 * INTERVAL + 5, INTERVAL);
    s.video = LAYOUTS[1].0;
    s.audio = LAYOUTS[1].1;
    s.pause = 1;
    let original = log(None, &s);
    let export = log(Some(obs_output_pause_bodies_encoded), &s);
    assert_eq!(original, export);
    let ops: Vec<(i64, i64)> = original.iter().map(|e| (e[0], e[1])).collect();
    assert_eq!(
        &ops[..9],
        [
            (OP_LOCK, 0),
            (OP_LOCK, 1),
            (OP_LOCK, 2),
            (OP_FIRST, 3),
            (OP_NOW, 3),
            (OP_UNLOCK, 2),
            (OP_UNLOCK, 1),
            (OP_UNLOCK, 0),
            (OP_RESULT, 1),
        ]
    );
    let ts = original[5][3];
    assert_ne!(ts, 0);
    for unlock in &original[5..8] {
        assert_eq!(unlock[3], ts, "{unlock:?}");
        assert_eq!(unlock[6], 1, "paused at the unlock");
    }
}

/// A refused raw unpause, as the probe sees it.
#[test]
fn raw_refusal_is_what_the_probe_sees() {
    let mut s = base(10 * INTERVAL, INTERVAL);
    s.raw = 1;
    let original = log(None, &s);
    assert_eq!(original, log(Some(obs_output_pause_bodies_raw), &s));
    let ops: Vec<i64> = original.iter().map(|e| e[0]).take(4).collect();
    assert_eq!(ops, [OP_LOCK, OP_NOW, OP_UNLOCK, OP_RESULT]);
    assert_eq!(original[3][1], 0, "refused");
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_output_pause_bodies_mutants() };
    assert_eq!(mutants, 12);
    let scripts: Vec<Script> = grid().collect();
    for index in 0..mutants {
        let caught = scripts.iter().any(|script| {
            // SAFETY: the oracle runs the original and the mutant on its own
            // objects.
            let differs = unsafe { oracle_output_pause_bodies_mutant_probe(index, script) };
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
    /// Any slot layout of distinct encoders, any record values (a non-zero
    /// interval), pause or unpause, encoded or raw.
    #[test]
    fn exports_match_the_originals(
        slots in Just((0..16i8).collect::<Vec<_>>()).prop_shuffle(),
        filled in 0u16..,
        last in prop::array::uniform5(0u64..1_000_000_000),
        start in prop::array::uniform5(prop_oneof![Just(0u64), 1u64..1_000_000_000]),
        end in prop::array::uniform5(prop_oneof![Just(0u64), 1u64..1_000_000_000]),
        offset in prop::array::uniform5(0u64..1_000_000_000),
        interval in 1u64..100_000_000,
        now in 0u64..2_000_000_000,
        paused in prop::array::uniform4(0u8..2),
        raw in any::<bool>(),
        pause in any::<bool>(),
    ) {
        let mut s = Script { last, start, end, offset, interval, now, paused, ..Script::default() };
        s.video = [-1; 10];
        s.audio = [-1; 6];
        // Up to four distinct encoders in distinct slots: slot k of the
        // shuffle gets encoder k when bit k of `filled` is set.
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
        s.raw = u8::from(raw);
        s.pause = u8::from(pause);
        prop_assert_eq!(probe(&s), 0, "{:?}", s);
    }
}
