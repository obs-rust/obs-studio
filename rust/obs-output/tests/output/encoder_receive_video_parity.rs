//! Tier 3 (#6693): the verbatim C `receive_video()` against the Rust export,
//! through the production adapter, over the same real-layout encoder (its
//! group, start time, flags, paired encoders behind weak references, pts,
//! timebase and divisor) and frame. The oracle records the profiler scope,
//! the group lock and unlock, every atomic load and store (which flag),
//! every paired reference taken and released, the pause check, the group
//! reconfigure and what `do_encode()` gets (the encode frame field by
//! field, whether its timestamp pointer is the frame's own, the start time
//! then), then the start time, its flag, the pts and the references still
//! held. The audio start decisions are the C originals. No intentional
//! differences.
use core::ffi::c_void;
use obs_output::ffi::encoder_receive_video::{EncoderFrame, receive_video};
use proptest::prelude::*;

type ReceiveVideoFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

/// `struct rv_script` of `oracle/encoder_receive_video.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    timestamp: u64,
    start_ts: u64,
    group_start: u64,
    cur_pts: i64,
    first_raw_ts: [u64; 3],
    timebase_num: u32,
    divisor: u32,
    has_group: u8,
    first_received: u8,
    paired_num: u8,
    alive: u8,
    paired_received: u8,
    pause: u8,
    success: u8,
    pad: u8,
}

const LOG_MAX: usize = 48;
const OP_PROFILE_START: i64 = 1;
const OP_PROFILE_END: i64 = 2;
const OP_LOCK: i64 = 3;
const OP_UNLOCK: i64 = 4;
const OP_LOAD: i64 = 5;
const OP_STORE: i64 = 6;
const OP_GET: i64 = 7;
const OP_RELEASE: i64 = 8;
const OP_PAUSE: i64 = 9;
const OP_RECONFIGURE: i64 = 10;
const OP_ENCODE: i64 = 11;
const OP_RESULT: i64 = 12;

unsafe extern "C" {
    fn oracle_encoder_receive_video_probe(actual: ReceiveVideoFn, script: *const Script) -> u32;
    fn oracle_encoder_receive_video_mutants() -> u32;
    fn oracle_encoder_receive_video_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_encoder_receive_video_script_size() -> usize;
    fn oracle_encoder_receive_video_frame_size() -> usize;
    fn oracle_encoder_receive_video_log(
        actual: Option<ReceiveVideoFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn export() -> ReceiveVideoFn {
    receive_video
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder and frame itself; the export
    // runs through the adapter on this thread.
    unsafe { oracle_encoder_receive_video_probe(export(), script) }
}

fn log(actual: Option<ReceiveVideoFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_encoder_receive_video_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

const TIMESTAMP: u64 = 5_000_000_000;

/// A paired encoder's state: gone, not received, late, ready.
fn paired_state(script: &mut Script, index: usize, state: u8) {
    let bit = 1u8 << index;
    if state != 0 {
        script.alive |= bit;
    }
    if state >= 2 {
        script.paired_received |= bit;
    }
    script.first_raw_ts[index] = if state == 2 {
        TIMESTAMP + 1
    } else {
        TIMESTAMP - 20_000_000
    };
}

/// Up to two paired encoders in each of their four states.
fn paired_configs() -> impl Iterator<Item = (u8, [u8; 2])> {
    (0..=2u8).flat_map(|num| {
        let states: u8 = 4u8.pow(u32::from(num));
        (0..states).map(move |s| (num, [s % 4, s / 4]))
    })
}

/// Group (none, waiting, ready), started, received, the paired encoders,
/// pause, encode result, timebase.
fn grid() -> impl Iterator<Item = Script> {
    (0..3u8).flat_map(|group| {
        (0..16u8).flat_map(move |bits| {
            paired_configs().flat_map(move |(paired_num, states)| {
                [(1u32, 1u32), (1001, 2)]
                    .into_iter()
                    .map(move |(timebase_num, divisor)| {
                        let mut script = Script {
                            timestamp: TIMESTAMP,
                            start_ts: if bits & 1 != 0 { TIMESTAMP - 1_000 } else { 0 },
                            group_start: if group == 2 { TIMESTAMP } else { TIMESTAMP + 1 },
                            cur_pts: 40,
                            timebase_num,
                            divisor,
                            has_group: u8::from(group != 0),
                            first_received: (bits >> 1) & 1,
                            paired_num,
                            pause: (bits >> 2) & 1,
                            success: (bits >> 3) & 1,
                            ..Script::default()
                        };
                        for (index, state) in states.into_iter().enumerate() {
                            if index < usize::from(paired_num) {
                                paired_state(&mut script, index, state);
                            }
                        }
                        script
                    })
            })
        })
    })
}

#[test]
fn layouts_match() {
    // SAFETY: size queries.
    let (script, frame) = unsafe {
        (
            oracle_encoder_receive_video_script_size(),
            oracle_encoder_receive_video_frame_size(),
        )
    };
    assert_eq!(script, core::mem::size_of::<Script>());
    assert_eq!(frame, core::mem::size_of::<EncoderFrame>());
}

#[test]
fn export_matches_the_original_on_every_grid_case() {
    let mut cases = 0usize;
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
        cases += 1;
    }
    assert_eq!(cases, 3 * 16 * 21 * 2);
}

/// The first frame of an encoder paired with a ready one, as the probe
/// sees it.
#[test]
fn first_paired_frame_is_what_the_probe_sees() {
    let mut script = Script {
        timestamp: TIMESTAMP,
        cur_pts: 0,
        timebase_num: 1001,
        divisor: 2,
        paired_num: 1,
        success: 1,
        ..Script::default()
    };
    paired_state(&mut script, 0, 3);
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [
            OP_PROFILE_START,
            OP_LOAD,
            OP_GET,
            OP_LOAD,
            OP_RELEASE,
            OP_PAUSE,
            OP_RECONFIGURE,
            OP_STORE,
            OP_ENCODE,
            OP_PROFILE_END,
            OP_RESULT,
        ]
    );
    // The encoder's own first_received, then the paired one's.
    assert_eq!(rust[1][1], 1);
    assert_eq!(rust[3][1], 10);
    // The pause check on the encoder's record at the frame's time.
    assert_eq!(&rust[5][1..3], &[1, i64::try_from(TIMESTAMP).expect("ts")]);
    // start_ts_set stored after start_ts.
    assert_eq!(rust[7][1], 2);
    assert_eq!(rust[7][3], i64::try_from(TIMESTAMP).expect("ts"));
    // do_encode() gets the encoder and the frame's own timestamp.
    assert_eq!(rust[8][1], 0b11 << 8);
    // The start time, its flag, the pts stepped by 1001 * 2, nothing held.
    assert_eq!(
        &rust[10][1..5],
        &[i64::try_from(TIMESTAMP).expect("ts"), 1, 2002, 0]
    );
}

#[test]
fn waiting_group_locks_and_unlocks_only() {
    let script = Script {
        timestamp: TIMESTAMP,
        group_start: TIMESTAMP + 1,
        has_group: 1,
        timebase_num: 1,
        divisor: 1,
        success: 1,
        ..Script::default()
    };
    let rust = log(Some(export()), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|e| e[0]).collect();
    assert_eq!(
        ops,
        [
            OP_PROFILE_START,
            OP_LOCK,
            OP_UNLOCK,
            OP_PROFILE_END,
            OP_RESULT
        ]
    );
    assert_eq!(rust[1][1], 1, "the group's mutex");
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_encoder_receive_video_mutants() };
    assert!(mutants >= 13);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_encoder_receive_video_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        timestamp in any::<u64>(),
        start_ts in prop_oneof![Just(0u64), any::<u64>()],
        group_start in any::<u64>(),
        group_same in any::<bool>(),
        cur_pts in any::<i64>(),
        first_raw_ts in any::<[u64; 3]>(),
        timebase_num in any::<u32>(),
        divisor in any::<u32>(),
        paired_num in 0..=3u8,
        bits in any::<u16>(),
    ) {
        let script = Script {
            timestamp,
            start_ts,
            group_start: if group_same { timestamp } else { group_start },
            cur_pts,
            first_raw_ts,
            timebase_num,
            divisor,
            has_group: u8::from(bits & 1 != 0),
            first_received: u8::from(bits & 2 != 0),
            paired_num,
            alive: u8::try_from((bits >> 2) & 7).expect("3 bits"),
            paired_received: u8::try_from((bits >> 5) & 7).expect("3 bits"),
            pause: u8::from(bits & 0x100 != 0),
            success: u8::from(bits & 0x200 != 0),
            pad: 0,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
