//! Tier 3 (#6690): the verbatim C `do_encode()` against the Rust export,
//! through the production adapter, over the same real-layout encoder
//! (profiler name, reconfigure flag, timebase, frame rate divisor, timing
//! array, recording `update()` and `encode()`) and frame. The oracle records
//! both profiler scopes, the name store, both source profiler timers, the
//! clock reads, what `update()` and `encode()` get (the packet field by
//! field), what `send_off_encoder_packet()` gets (the packet and the timing
//! array then), then the return value, the flag, the profiler name and the
//! timing array. The C timebase helper is the original. No intentional
//! differences.
use core::ffi::c_void;
use obs_output::ffi::encoder_do_encode::do_encode;
use proptest::prelude::*;

type DoEncodeFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *const u64) -> bool;

/// `struct de_script` of `oracle/encoder_do_encode.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    frame_pts: i64,
    frame_cts: u64,
    timebase_num: u32,
    timebase_den: u32,
    divisor: u32,
    times_num: u8,
    name_set: u8,
    reconfigure: u8,
    has_cts: u8,
    success: u8,
    received: u8,
    writes_received: u8,
    pad: [u8; 5],
}

const LOG_MAX: usize = 32;
const OP_PROFILE_START: i64 = 1;
const OP_PROFILE_END: i64 = 2;
const OP_NAME_STORE: i64 = 3;
const OP_STORE_NAME: i64 = 4;
const OP_SETTINGS_BEGIN: i64 = 5;
const OP_SETTINGS_END: i64 = 6;
const OP_UPDATE: i64 = 7;
const OP_TIME: i64 = 8;
const OP_ENCODER_BEGIN: i64 = 9;
const OP_ENCODER_END: i64 = 10;
const OP_ENCODE: i64 = 11;
const OP_SEND_OFF: i64 = 12;
const OP_RESULT: i64 = 13;
const OP_TIMES: i64 = 14;

unsafe extern "C" {
    fn oracle_encoder_do_encode_probe(actual: DoEncodeFn, script: *const Script) -> u32;
    fn oracle_encoder_do_encode_mutants() -> u32;
    fn oracle_encoder_do_encode_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_do_encode_script_size() -> usize;
    fn oracle_encoder_do_encode_log(
        actual: Option<DoEncodeFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn export() -> DoEncodeFn {
    do_encode
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder and frame itself; the export
    // runs through the adapter on this thread.
    unsafe { oracle_encoder_do_encode_probe(export(), script) }
}

fn log(actual: Option<DoEncodeFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_encoder_do_encode_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// Timebase, timebase_den and divisor: 30 fps, 59.94 by 2, 48 kHz audio,
/// a product that wraps, a divisor of 0.
const TIMEBASES: [(u32, u32, u32); 5] = [
    (1, 30, 1),
    (1001, 60_000, 2),
    (1, 48_000, 1),
    (0x8000_0001, 0xffff_ffff, 2),
    (7, 0, 0),
];

/// Name set, reconfigure, frame timestamp, success, received written and
/// its value (6 bits); existing timing entries; timebase.
fn grid() -> impl Iterator<Item = Script> {
    (0..64u8).flat_map(|bits| {
        (0..=2u8).flat_map(move |times_num| {
            TIMEBASES
                .into_iter()
                .map(move |(timebase_num, timebase_den, divisor)| Script {
                    frame_pts: 33,
                    frame_cts: 5_000_000_000,
                    timebase_num,
                    timebase_den,
                    divisor,
                    times_num,
                    name_set: bits & 1,
                    reconfigure: (bits >> 1) & 1,
                    has_cts: (bits >> 2) & 1,
                    success: (bits >> 3) & 1,
                    writes_received: (bits >> 4) & 1,
                    received: (bits >> 5) & 1,
                    pad: [0; 5],
                })
        })
    })
}

#[test]
fn script_layout_matches() {
    // SAFETY: a size query.
    let size = unsafe { oracle_encoder_do_encode_script_size() };
    assert_eq!(size, core::mem::size_of::<Script>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 64 * 3 * 5);
}

/// A first video frame with a reconfigure pending and one timing entry
/// already queued, as the probe sees it.
#[test]
fn first_video_frame_is_what_the_probe_sees() {
    let script = Script {
        frame_pts: 33,
        frame_cts: 5_000_000_000,
        timebase_num: 1001,
        timebase_den: 60_000,
        divisor: 2,
        times_num: 1,
        reconfigure: 1,
        has_cts: 1,
        success: 1,
        received: 1,
        writes_received: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [
            OP_PROFILE_START,
            OP_NAME_STORE,
            OP_STORE_NAME,
            OP_SETTINGS_BEGIN,
            OP_UPDATE,
            OP_SETTINGS_END,
            OP_TIME,
            OP_PROFILE_START,
            OP_ENCODER_BEGIN,
            OP_ENCODE,
            OP_ENCODER_END,
            OP_PROFILE_END,
            OP_TIME,
            OP_SEND_OFF,
            OP_PROFILE_END,
            OP_RESULT,
            OP_TIMES,
        ]
    );
    // update() gets the plugin data and the settings.
    assert_eq!(&rust[4][1..3], &[1, 1]);
    // encode() gets the plugin data and the frame, received false, the
    // array still at one entry.
    assert_eq!(rust[9][1], 0b011);
    assert_eq!(rust[9][3], 1);
    // The hand-off: success and received, the encoder, the packet encode()
    // filled; the entry appended (two now).
    assert_eq!(rust[13][1], 0b1111);
    assert_eq!(rust[13][3], 2);
    // Returned true, the flag cleared, the name stored.
    assert_eq!(&rust[15][1..3], &[1, 0]);
    assert_eq!(rust[16][1], 2);
}

#[test]
fn failed_audio_encode_hands_off_and_returns_false() {
    let script = Script {
        frame_pts: 7,
        timebase_num: 1,
        timebase_den: 48_000,
        divisor: 1,
        name_set: 1,
        writes_received: 1,
        received: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let send = rust.iter().find(|e| e[0] == OP_SEND_OFF).expect("hand-off");
    assert_eq!(
        send[1], 0b1110,
        "not a success, received, the encoder and packet"
    );
    let result = rust.iter().find(|e| e[0] == OP_RESULT).expect("result");
    assert_eq!(result[1], 0);
    assert_eq!(rust.iter().filter(|e| e[0] == OP_TIME).count(), 1);
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_do_encode_mutants() };
    assert!(mutants >= 11);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_encoder_do_encode_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        frame_pts in -(1i64 << 62)..(1i64 << 62),
        frame_cts in any::<u64>(),
        timebase_num in any::<u32>(),
        timebase_den in any::<u32>(),
        divisor in any::<u32>(),
        times_num in 0..=4u8,
        bits in 0..64u8,
    ) {
        let script = Script {
            frame_pts,
            frame_cts,
            timebase_num,
            timebase_den,
            divisor,
            times_num,
            name_set: bits & 1,
            reconfigure: (bits >> 1) & 1,
            has_cts: (bits >> 2) & 1,
            success: (bits >> 3) & 1,
            writes_received: (bits >> 4) & 1,
            received: (bits >> 5) & 1,
            pad: [0; 5],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
