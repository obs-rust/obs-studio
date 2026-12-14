//! Tier 3 (#6740): the verbatim C `default_encoded_callback()` against the
//! Rust export `obs_output_encoded_callback()`, over the same real-layout
//! output and encoder packet. The export runs the production adapter;
//! recording stand-ins for `data_active()`, `get_encoder_index()`, the
//! profiler's begin and end, the plugin's `encoded_packet` and
//! `obs_encoder_packet_release()` log each step, whether it got the
//! output's own record, its scalar argument and the packet's `track_idx`,
//! the output's `delivered_packet` and `total_frames` when it ran. The log
//! and the state afterwards must match. Planted mutants of the original run
//! through the same fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_encoded_callback::obs_output_encoded_callback;
use proptest::prelude::*;

type CallbackFn = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

const LOG_MAX: usize = 10;

const DATA_ACTIVE: u32 = 1;
const TRACK_INDEX: u32 = 2;
const PROFILER_BEGIN: u32 = 3;
const ENCODED_PACKET: u32 = 4;
const PROFILER_END: u32 = 5;
const RELEASE: u32 = 6;

/// `struct oec_input` of `oracle/output_encoded_callback.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    start: u64,
    delay_ns: u64,
    total_frames: i64,
    track_index: u64,
    initial_track_idx: u64,
    active: u8,
    video: u8,
    delivered: u8,
    pad: [u8; 5],
}

/// `struct oec_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
    track_idx: u64,
    total_frames: i64,
    delivered: u32,
    pad: u32,
}

/// `struct oec_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    track_idx: u64,
    total_frames: i64,
    delivered: u32,
    log_count: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_encoded_callback_layout(out: *mut usize);
    fn oracle_output_encoded_callback_run(
        fun: Option<CallbackFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_encoded_callback_mutants() -> u32;
    fn oracle_output_encoded_callback_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn run(fun: Option<CallbackFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and packet itself; the callback
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_encoded_callback_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_encoded_callback), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_encoded_callback_mutant_run(index, input, &raw mut out) };
    out
}

#[allow(clippy::too_many_arguments)]
fn input(
    active: bool,
    video: bool,
    delay_ns: u64,
    start: u64,
    total_frames: i64,
    track_index: u64,
    initial_track_idx: u64,
    delivered: bool,
) -> Input {
    Input {
        start,
        delay_ns,
        total_frames,
        track_index,
        initial_track_idx,
        active: u8::from(active),
        video: u8::from(video),
        delivered: u8::from(delivered),
        pad: [0; 5],
    }
}

/// Every combination of the answers over edge delays, starts, counts and
/// track indexes.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for active in [false, true] {
        for video in [false, true] {
            for delay_ns in [0, 1, 20_000_000_000, u64::MAX] {
                for start in [0, 1, u64::MAX] {
                    for total_frames in [0, 41, i64::from(i32::MAX - 1)] {
                        for (track_index, initial) in [(0, 0), (0, 5), (3, 0), (5, 5)] {
                            for delivered in [false, true] {
                                out.push(input(
                                    active,
                                    video,
                                    delay_ns,
                                    start,
                                    total_frames,
                                    track_index,
                                    initial,
                                    delivered,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 3];
    // SAFETY: three slots.
    unsafe { oracle_output_encoded_callback_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
    assert_eq!(out[2], size_of::<usize>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.log_count >= 1, "{case:?}");
        assert!(
            c.log
                .iter()
                .take(usize::try_from(c.log_count).unwrap())
                .all(|e| e.ok == 1),
            "{case:?}"
        );
        assert_eq!(rust(&case), c, "{case:?}");
    }
}

fn ops(run: &Run) -> Vec<u32> {
    run.log
        .iter()
        .take(usize::try_from(run.log_count).unwrap())
        .map(|e| e.op)
        .collect()
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // Active video, delayed: index, (flag), begin, call, end, (count),
    // release.
    let c = original(&input(true, true, 7, 9, 41, 3, 0, false));
    assert_eq!(
        ops(&c),
        [
            DATA_ACTIVE,
            TRACK_INDEX,
            PROFILER_BEGIN,
            ENCODED_PACKET,
            PROFILER_END,
            RELEASE
        ]
    );
    // The call sees the track index and the flag; the release sees the
    // count.
    assert_eq!(c.log[3].track_idx, 3);
    assert_eq!(c.log[3].delivered, 1);
    assert_eq!(c.log[3].total_frames, 41);
    assert_eq!(c.log[4].arg, 9);
    assert_eq!(c.log[5].total_frames, 42);
    assert_eq!((c.track_idx, c.total_frames, c.delivered), (3, 42, 1));
    // Active audio: delivered, not counted.
    let c = original(&input(true, false, 0, 9, 41, 2, 0, false));
    assert_eq!(c.total_frames, 41);
    assert_eq!(c.delivered, 1);
    // Inactive and delayed: only the check and the release, nothing set.
    let c = original(&input(false, true, 7, 9, 41, 3, 5, false));
    assert_eq!(ops(&c), [DATA_ACTIVE, RELEASE]);
    assert_eq!((c.track_idx, c.total_frames, c.delivered), (5, 41, 0));
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_encoded_callback_mutants() };
    assert_eq!(count, 10);
    let cases = grid();
    for index in 0..count {
        assert!(
            cases
                .iter()
                .any(|case| mutant(index, case) != original(case)),
            "mutant {index} not caught"
        );
    }
}

proptest! {
    #[test]
    fn rust_matches_the_original_on_any_input(
        active in any::<bool>(),
        video in any::<bool>(),
        delay_ns in prop_oneof![Just(0u64), any::<u64>()],
        start in any::<u64>(),
        total_frames in 0..i32::MAX,
        track_index in 0u64..6,
        initial in 0u64..6,
        delivered in any::<bool>(),
    ) {
        let case = input(
            active,
            video,
            delay_ns,
            start,
            i64::from(total_frames),
            track_index,
            initial,
            delivered,
        );
        prop_assert_eq!(rust(&case), original(&case));
    }
}
