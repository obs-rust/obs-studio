//! Tier 3 (#7706): the C block of `gpu_encode_thread()` that decides which encoders
//! take a frame against the Rust export, through the production adapter, over the same
//! real-layout encoder. The oracle records the group lock and unlock, every paired
//! reference taken and released, the pause check, the group reconfigure and the settings
//! update, each with the encoder's counter, start time and requested flag then, and
//! after the call the result, the packet's timebase, the fields and the references still
//! held. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::gpu_encode_accept::{PacketTimebase, obs_gpu_encode_accept};
use proptest::prelude::*;

type AcceptFn = unsafe extern "C" fn(*mut c_void, u64, *mut PacketTimebase) -> bool;

/// `struct ga_script` of `oracle/gpu_encode_accept.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Script {
    timestamp: u64,
    start_ts: u64,
    group_start: u64,
    first_raw_ts: [u64; 3],
    timebase_num: u32,
    timebase_den: u32,
    divisor: u32,
    counter: u32,
    failed: u8,
    has_group: u8,
    first_received: u8,
    paired_num: u8,
    alive: u8,
    paired_received: u8,
    pause: u8,
    reconfigure: u8,
}

const LOG_MAX: usize = 48;
const OP_PAUSE: i64 = 5;
const OP_RECONFIGURE: i64 = 6;
const OP_BEGIN: i64 = 7;
const OP_UPDATE: i64 = 8;
const OP_END: i64 = 9;
const OP_RESULT: i64 = 10;
const OP_TIMEBASE: i64 = 11;
const OP_FIELDS: i64 = 12;

unsafe extern "C" {
    fn oracle_gpu_encode_accept_probe(actual: AcceptFn, script: *const Script) -> u32;
    fn oracle_gpu_encode_accept_mutants() -> u32;
    fn oracle_gpu_encode_accept_mutant_probe(index: u32, script: *const Script) -> u32;
    fn oracle_gpu_encode_accept_script_size() -> usize;
    fn oracle_gpu_encode_accept_log(
        actual: Option<AcceptFn>,
        script: *const Script,
        out: *mut [[i64; 5]; LOG_MAX],
    ) -> u32;
}

fn probe(script: &Script) -> u32 {
    // SAFETY: the oracle builds the encoder itself; the export runs through the adapter
    // on this thread.
    unsafe { oracle_gpu_encode_accept_probe(obs_gpu_encode_accept, script) }
}

fn log(actual: Option<AcceptFn>, script: &Script) -> Vec<[i64; 5]> {
    let mut out = [[0i64; 5]; LOG_MAX];
    // SAFETY: as for `probe`; `out` holds LOG_MAX entries.
    let count = unsafe { oracle_gpu_encode_accept_log(actual, script, &raw mut out) };
    let count = usize::try_from(count).expect("count");
    assert!(count <= LOG_MAX, "log overflowed");
    out[..count].to_vec()
}

const TIMESTAMP: u64 = 5_000_000_000;

/// A paired encoder's state: gone, not received, late, ready.
fn paired_state(script: &mut Script, index: usize, state: u8) {
    script.alive |= u8::from(state != 0) << index;
    script.paired_received |= u8::from(state >= 2) << index;
    script.first_raw_ts[index] = if state == 2 {
        TIMESTAMP + 1
    } else {
        TIMESTAMP - 20_000_000
    };
}

/// Every combination of: the group (none, waiting, ready), the flags, up to two paired
/// encoders in each state, the requested updates and three divisor positions.
fn grid() -> impl Iterator<Item = Script> {
    let paired = (0..=2u8)
        .flat_map(|num| (0..4u8.pow(u32::from(num))).map(move |s| (num, [s % 4, s / 4])))
        .collect::<Vec<_>>();
    (0..3u8).flat_map(move |group| {
        let paired = paired.clone();
        (0..64u8).flat_map(move |bits| {
            paired.clone().into_iter().flat_map(move |(num, states)| {
                [(1u32, 0u32), (3, 0), (3, 2)].map(|(divisor, counter)| {
                    let mut script = Script {
                        timestamp: TIMESTAMP,
                        start_ts: if bits & 1 != 0 { TIMESTAMP - 1_000 } else { 0 },
                        group_start: if group == 2 { TIMESTAMP } else { TIMESTAMP + 1 },
                        timebase_num: 1001,
                        timebase_den: 60_000,
                        divisor,
                        counter,
                        failed: (bits >> 3) & 1,
                        has_group: u8::from(group != 0),
                        first_received: (bits >> 1) & 1,
                        paired_num: num,
                        pause: (bits >> 2) & 1,
                        reconfigure: (bits >> 4) & 3,
                        ..Script::default()
                    };
                    for (index, state) in states.into_iter().enumerate().take(usize::from(num)) {
                        paired_state(&mut script, index, state);
                    }
                    script
                })
            })
        })
    })
}

#[test]
fn script_layout_matches() {
    // SAFETY: a size.
    assert_eq!(
        unsafe { oracle_gpu_encode_accept_script_size() },
        size_of::<Script>()
    );
}

#[test]
fn every_gate_matches_the_original() {
    for script in grid() {
        assert_eq!(probe(&script), 0, "{script:?}");
    }
}

/// The comparison alone would also hold if both sides logged nothing.
#[test]
fn a_taken_first_frame_logs_every_step() {
    let script = Script {
        timestamp: TIMESTAMP,
        timebase_num: 1001,
        timebase_den: 60_000,
        divisor: 2,
        reconfigure: 2,
        ..Script::default()
    };
    let rust = log(Some(obs_gpu_encode_accept), &script);
    assert_eq!(rust, log(None, &script));
    let ops: Vec<i64> = rust.iter().map(|entry| entry[0]).collect();
    assert_eq!(
        ops,
        [
            OP_PAUSE,
            OP_RECONFIGURE,
            OP_BEGIN,
            OP_UPDATE,
            OP_END,
            OP_RESULT,
            OP_TIMEBASE,
            OP_FIELDS
        ]
    );
    // Taken, nothing held, start_ts_set.
    assert_eq!(rust[5][1..4], [1, 0, 1]);
    assert_eq!(rust[6][1..3], [2002, 60_000]);
    // The counter, the start time, and no update left to do.
    let start = i64::try_from(TIMESTAMP).expect("ts");
    assert_eq!(rust[7][2..5], [1, start, 0]);
}

#[test]
fn planted_mutants_are_caught() {
    // SAFETY: a count.
    let mutants = unsafe { oracle_gpu_encode_accept_mutants() };
    assert_eq!(mutants, 20);
    for index in 0..mutants {
        let caught = grid().any(|script| {
            // SAFETY: the oracle runs the original and the mutant itself.
            unsafe { oracle_gpu_encode_accept_mutant_probe(index, &script) & 1 != 0 }
        });
        assert!(caught, "mutant {index} not caught");
    }
}

proptest! {
    #[test]
    fn export_matches_the_original(
        (timestamp, group_start, group_same) in (any::<u64>(), any::<u64>(), any::<bool>()),
        start_ts in prop_oneof![Just(0u64), any::<u64>()],
        first_raw_ts in any::<[u64; 3]>(),
        (timebase_num, timebase_den) in any::<(u32, u32)>(),
        divisor in prop_oneof![0..5u32, any::<u32>()],
        counter in prop_oneof![Just(0u32), 0..5u32, any::<u32>()],
        paired_num in 0..=3u8,
        bits in any::<u16>(),
    ) {
        let bit = |index: u16| u8::from(bits >> index & 1 != 0);
        let three = |shift: u16| u8::try_from(bits >> shift & 7).expect("3 bits");
        let script = Script {
            timestamp,
            start_ts,
            group_start: if group_same { timestamp } else { group_start },
            first_raw_ts,
            timebase_num,
            timebase_den,
            divisor,
            counter,
            failed: u8::from(bits >> 12 == 0),
            has_group: bit(0),
            first_received: bit(1),
            paired_num,
            alive: three(2),
            paired_received: three(5),
            pause: bit(8),
            reconfigure: three(9) & 3,
        };
        prop_assert_eq!(probe(&script), 0, "{:?}", script);
    }
}
