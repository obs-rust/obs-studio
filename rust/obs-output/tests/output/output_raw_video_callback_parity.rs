//! Tier 3 (#6734): the verbatim C `default_raw_video_callback()` against
//! the Rust export `obs_output_raw_video_callback()`, over the same
//! real-layout output and frame. The export runs the production adapter;
//! recording stand-ins for the pause check, `data_active()`, the profiler's
//! begin and end and the plugin's `raw_video` log each step, whether it got
//! the output's own record (pause, counters, data, frame), its scalar
//! argument and `total_frames` when it ran. The log and `total_frames`
//! afterwards must match. Planted mutants of the original run through the
//! same fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_raw_video_callback::obs_output_raw_video_callback;
use proptest::prelude::*;

type CallbackFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const LOG_MAX: usize = 8;

/// `struct orv_input` of `oracle/output_raw_video_callback.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    timestamp: u64,
    start: u64,
    total_frames: i64,
    paused: u8,
    active: u8,
    pad: [u8; 6],
}

/// `struct orv_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
    total_frames: i64,
}

/// `struct orv_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    total_frames: i64,
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_raw_video_callback_layout(out: *mut usize);
    fn oracle_output_raw_video_callback_run(
        fun: Option<CallbackFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_raw_video_callback_mutants() -> u32;
    fn oracle_output_raw_video_callback_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn run(fun: Option<CallbackFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and frame itself; the callback
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_raw_video_callback_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_raw_video_callback), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_raw_video_callback_mutant_run(index, input, &raw mut out) };
    out
}

fn input(timestamp: u64, paused: bool, active: bool, start: u64, total_frames: i64) -> Input {
    Input {
        timestamp,
        start,
        total_frames,
        paused: u8::from(paused),
        active: u8::from(active),
        pad: [0; 6],
    }
}

/// Every combination of the answers over edge timestamps, starts and counts.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for timestamp in [0, 1, 33_333_333, u64::MAX] {
        for start in [0, 1, u64::MAX] {
            for total_frames in [0, 41, i64::from(i32::MAX - 1)] {
                for paused in [false, true] {
                    for active in [false, true] {
                        out.push(input(timestamp, paused, active, start, total_frames));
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
    unsafe { oracle_output_raw_video_callback_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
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

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // Unpaused and active: pause check, active check, begin, call, end, then
    // the count.
    let c = original(&input(5, false, true, 9, 41));
    let ops: Vec<u32> = c.log.iter().take(5).map(|e| e.op).collect();
    assert_eq!(ops, [1, 2, 3, 4, 5]);
    assert_eq!(c.log_count, 5);
    assert_eq!(c.log[0].arg, 5);
    assert_eq!(c.log[4].arg, 9);
    assert_eq!(c.total_frames, 42);
    // Paused: only the pause check, no count.
    let c = original(&input(5, true, true, 9, 41));
    assert_eq!(c.log_count, 1);
    assert_eq!(c.total_frames, 41);
    // Inactive: counted, not delivered.
    let c = original(&input(5, false, false, 9, 41));
    assert_eq!(c.log_count, 2);
    assert_eq!(c.total_frames, 42);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_raw_video_callback_mutants() };
    assert_eq!(count, 8);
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
        timestamp in any::<u64>(),
        start in any::<u64>(),
        total_frames in 0..i32::MAX,
        paused in any::<bool>(),
        active in any::<bool>(),
    ) {
        let case = input(timestamp, paused, active, start, i64::from(total_frames));
        prop_assert_eq!(rust(&case), original(&case));
    }
}
