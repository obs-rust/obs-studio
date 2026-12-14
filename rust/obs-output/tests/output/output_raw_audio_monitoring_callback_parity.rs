//! Tier 3 (#6792): the verbatim C `raw_audio_monitoring_callback()` against
//! the Rust export `obs_output_raw_audio_monitoring_callback()`, over the
//! same real-layout output and packet (or a NULL packet). The export runs
//! the production adapter; recording stand-ins for `data_active()` and the
//! plugin's `raw_audio_monitoring` log each step, whether it got the
//! output's own records and the caller's packet unchanged, and the packet's
//! frame count. The logs must match. Planted mutants of the original run
//! through the same fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_raw_audio_monitoring_callback::obs_output_raw_audio_monitoring_callback;
use proptest::prelude::*;

type CallbackFn = unsafe extern "C" fn(*mut c_void, *mut c_void);

const LOG_MAX: usize = 8;

/// `struct orm_input` of `oracle/output_raw_audio_monitoring_callback.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    timestamp: u64,
    frames: u32,
    has_packet: u8,
    active: u8,
    pad: [u8; 2],
}

/// `struct orm_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
}

/// `struct orm_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

unsafe extern "C" {
    fn oracle_output_raw_audio_monitoring_callback_layout(out: *mut usize);
    fn oracle_output_raw_audio_monitoring_callback_run(
        fun: Option<CallbackFn>,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_raw_audio_monitoring_callback_mutants() -> u32;
    fn oracle_output_raw_audio_monitoring_callback_mutant_run(
        index: u32,
        input: *const Input,
        run: *mut Run,
    );
}

fn run(fun: Option<CallbackFn>, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output and packet itself; the callback
    // runs on this thread over its stand-ins.
    unsafe { oracle_output_raw_audio_monitoring_callback_run(fun, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(None, input)
}

fn rust(input: &Input) -> Run {
    run(Some(obs_output_raw_audio_monitoring_callback), input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_raw_audio_monitoring_callback_mutant_run(index, input, &raw mut out) };
    out
}

fn input(has_packet: bool, frames: u32, active: bool, timestamp: u64) -> Input {
    Input {
        timestamp,
        frames,
        has_packet: u8::from(has_packet),
        active: u8::from(active),
        pad: [0; 2],
    }
}

/// Every combination over NULL, empty, one-frame and full packets.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for has_packet in [false, true] {
        for frames in [0, 1, 2, 1024, u32::MAX] {
            for active in [false, true] {
                for timestamp in [0, 1, u64::MAX] {
                    out.push(input(has_packet, frames, active, timestamp));
                }
            }
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 2];
    // SAFETY: two slots.
    unsafe { oracle_output_raw_audio_monitoring_callback_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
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
    // NULL and empty packets: nothing asked.
    assert_eq!(original(&input(false, 1024, true, 5)).log_count, 0);
    assert_eq!(original(&input(true, 0, true, 5)).log_count, 0);
    // Inactive: asked, not delivered.
    let c = original(&input(true, 1024, false, 5));
    assert_eq!(c.log_count, 1);
    assert_eq!(c.log[0].op, 1);
    // Active: asked, then delivered with the same packet.
    let c = original(&input(true, 1024, true, 5));
    assert_eq!(c.log_count, 2);
    assert_eq!((c.log[0].op, c.log[1].op), (1, 2));
    assert_eq!(c.log[1].arg, 1024);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_raw_audio_monitoring_callback_mutants() };
    assert_eq!(count, 7);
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
        has_packet in any::<bool>(),
        frames in prop_oneof![Just(0u32), Just(1u32), any::<u32>()],
        active in any::<bool>(),
        timestamp in any::<u64>(),
    ) {
        let case = input(has_packet, frames, active, timestamp);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
