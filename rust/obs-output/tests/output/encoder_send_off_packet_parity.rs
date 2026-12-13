//! Tier 3 (#6687): the verbatim C `send_off_encoder_packet()` against the
//! Rust export, through the production adapter, over the same real-layout
//! encoder (first_received, offset_usec, start_ts, pause offset, timing
//! array, callbacks) and packet. The oracle records the error log and
//! `full_stop()`, every lock and unlock with the locks held, the debug log,
//! each `obs_encoder_send_packet()` (the callback's index, the packet, the
//! timing it got and the packet's timestamps at that moment), then the
//! encoder's flag, offset, frame count and timing array, and the packet.
//! The C timestamp helpers are the originals. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::encoder_send_off_packet::send_off_encoder_packet;
use obs_output::ffi::output_delay::encoder_packet;
use proptest::prelude::*;

type SendOffFn = unsafe extern "C" fn(*mut c_void, bool, bool, *mut encoder_packet);

/// `struct so_script` of `oracle/encoder_send_off_packet.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    dts: i64,
    pts: i64,
    offset_usec: i64,
    start_ts: u64,
    pause_ts_offset: u64,
    times_pts: [i64; 4],
    timebase_den: i32,
    packet_type: i32,
    times_num: u8,
    callbacks: u8,
    success: u8,
    received: u8,
    first_received: u8,
    pad: [u8; 3],
}

const LOG_MAX: usize = 24;
const OP_BLOG: i64 = 1;
const OP_FULL_STOP: i64 = 2;
const OP_LOCK: i64 = 3;
const OP_UNLOCK: i64 = 4;
const OP_SEND: i64 = 5;
const OP_SEND_TIME: i64 = 6;
const OP_ENCODER: i64 = 7;
const OP_TIMES: i64 = 8;
const OP_PACKET: i64 = 9;

unsafe extern "C" {
    fn oracle_encoder_send_off_packet_probe(actual: SendOffFn, script: *const Script) -> u32;
    fn oracle_encoder_send_off_packet_mutants() -> u32;
    fn oracle_encoder_send_off_packet_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_send_off_packet_script_size() -> usize;
    fn oracle_encoder_send_off_packet_log(
        send_off: Option<SendOffFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn export() -> SendOffFn {
    send_off_encoder_packet
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder and packet itself; the export
    // runs through the adapter on this thread.
    unsafe { oracle_encoder_send_off_packet_probe(export(), script) }
}

fn log(send_off: Option<SendOffFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_encoder_send_off_packet_log(send_off, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

/// The timing arrays: none, no match, one match, two matches (the newest
/// wins), a match first.
const TIMES: [(u8, [i64; 4]); 5] = [
    (0, [0; 4]),
    (2, [1, 2, 0, 0]),
    (3, [1, 33, 4, 0]),
    (4, [33, 2, 33, 5]),
    (1, [33, 0, 0, 0]),
];

/// Success, received and first_received; type; timing array; callbacks;
/// pause offset; DTS and timebase.
fn grid() -> impl Iterator<Item = Script> {
    (0..8u8).flat_map(|bits| {
        [0i32, 1, 2].into_iter().flat_map(move |packet_type| {
            TIMES.into_iter().flat_map(move |(times_num, times_pts)| {
                (0..=3u8).flat_map(move |callbacks| {
                    [0u64, 2_500_000_000]
                        .into_iter()
                        .flat_map(move |pause_ts_offset| {
                            [(33i64, 30i32), (-2, 1000), (90_000, 90_000)]
                                .into_iter()
                                .map(move |(dts, timebase_den)| Script {
                                    dts,
                                    pts: 33,
                                    offset_usec: 40_000,
                                    start_ts: 5_000_000_000,
                                    pause_ts_offset,
                                    times_pts,
                                    timebase_den,
                                    packet_type,
                                    times_num,
                                    callbacks,
                                    success: bits & 1,
                                    received: (bits >> 1) & 1,
                                    first_received: (bits >> 2) & 1,
                                    pad: [0; 3],
                                })
                        })
                })
            })
        })
    })
}

#[test]
fn script_layout_matches() {
    // SAFETY: a size query.
    let size = unsafe { oracle_encoder_send_off_packet_script_size() };
    assert_eq!(size, core::mem::size_of::<Script>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 8 * 3 * 5 * 4 * 2 * 3);
}

/// A first video packet with two timing entries for its PTS and three
/// callbacks, as the probe sees it.
#[test]
fn first_video_packet_is_what_the_probe_sees() {
    let script = Script {
        dts: 33,
        pts: 33,
        start_ts: 5_000_000_000,
        pause_ts_offset: 2_500_000_000,
        times_pts: [33, 2, 33, 5],
        timebase_den: 30,
        packet_type: 1,
        times_num: 4,
        callbacks: 3,
        success: 1,
        received: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [
            OP_LOCK,
            OP_UNLOCK,
            OP_LOCK,
            OP_SEND,
            OP_SEND_TIME,
            OP_SEND,
            OP_SEND_TIME,
            OP_SEND,
            OP_SEND_TIME,
            OP_UNLOCK,
            OP_ENCODER,
            OP_TIMES,
            OP_PACKET,
        ]
    );
    assert_eq!(&rust[0][1..3], &[1, 0], "pause.mutex, nothing held");
    // Newest callback first, with callbacks_mutex held (bit 1 << 3), the
    // packet and a timing; the timestamps already set.
    assert_eq!(rust[3][1..].to_vec(), [2, 0b1_0011, 5_000_000, 7_500_000]);
    assert_eq!(rust[5][1], 1);
    assert_eq!(rust[7][1], 0);
    // The newest entry with pts 33 (index 2), copied out (not inside the
    // array), the array already down to 3.
    assert_eq!(&rust[4][2..5], &[33, 0, 3]);
    // first_received, the offset (dts 33 at 1/30), one more frame.
    assert_eq!(&rust[10][1..5], &[1, 1_100_000, 8, 0]);
    assert_eq!(rust[11][1], 3);
    assert_eq!(&rust[12][1..4], &[5_000_000, 7_500_000, 1]);
}

#[test]
fn failed_encode_and_missing_timing_log_the_same_lines() {
    for (success, times_num, level) in [(0u8, 0u8, 100i64), (1, 0, 400)] {
        let script = Script {
            dts: 1,
            pts: 1,
            timebase_den: 30,
            packet_type: 1,
            times_num,
            callbacks: 1,
            success,
            received: 1,
            ..Script::default()
        };
        let rust = log(Some(export()), &script);
        assert_eq!(rust, log(None, &script));
        let blog = rust.iter().find(|e| e[0] == OP_BLOG).expect("a log line");
        assert_eq!(blog[1], level);
        if success == 0 {
            assert!(rust.iter().any(|e| e[0] == OP_FULL_STOP));
        }
    }
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_send_off_packet_mutants() };
    assert!(mutants >= 10);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_encoder_send_off_packet_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        dts in -(1i64 << 40)..(1i64 << 40),
        pts in 0..6i64,
        offset_usec in any::<i64>(),
        start_ts in any::<u64>(),
        pause_ts_offset in any::<u64>(),
        times_pts in prop::array::uniform4(0..6i64),
        timebase_den in 1..=1_000_000i32,
        packet_type in -1..3i32,
        times_num in 0..=4u8,
        callbacks in 0..=4u8,
        bits in 0..8u8,
    ) {
        let script = Script {
            dts,
            pts,
            offset_usec,
            start_ts,
            pause_ts_offset,
            times_pts,
            timebase_den,
            packet_type,
            times_num,
            callbacks,
            success: bits & 1,
            received: (bits >> 1) & 1,
            first_received: (bits >> 2) & 1,
            pad: [0; 3],
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
