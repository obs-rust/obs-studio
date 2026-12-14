//! Tier 3 (#6821): the verbatim C `start_audio_encoders()`,
//! `start_video_encoders()`, `stop_audio_encoders()` and
//! `stop_video_encoders()` against the Rust exports
//! `obs_output_start_audio_encoders()` and its three siblings, over the same
//! real-layout output whose slots hold a distinct marker encoder or NULL.
//! The exports run the production adapter; recording stand-ins for
//! `obs_encoder_start()` and `obs_encoder_stop()` log each call, which
//! slot's encoder it got, which callback, and whether its param is the
//! output itself. The logs must match. Planted mutants of the originals run
//! through the same fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_start_stop_encoders::{
    EncodedCallback, obs_output_start_audio_encoders, obs_output_start_video_encoders,
    obs_output_stop_audio_encoders, obs_output_stop_video_encoders,
};
use proptest::prelude::*;

type EncodersFn = unsafe extern "C" fn(*mut c_void, EncodedCallback);

const LOG_MAX: usize = 16;
const START: u32 = 1;
const STOP: u32 = 2;
const START_AUDIO: u8 = 0;
const START_VIDEO: u8 = 1;
const STOP_AUDIO: u8 = 2;
const STOP_VIDEO: u8 = 3;
const AUDIO_ALL: u32 = (1 << 6) - 1;
const VIDEO_ALL: u32 = (1 << 10) - 1;

/// `struct sse_input` of `oracle/output_start_stop_encoders.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Input {
    audio_mask: u32,
    video_mask: u32,
    func: u8,
    cb: u8,
    pad: [u8; 6],
}

/// `struct sse_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u64,
}

/// `struct sse_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    pad: u32,
    log: [Entry; LOG_MAX],
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
}

/// `struct sse_fns`.
#[repr(C)]
struct Fns {
    fns: [EncodersFn; 4],
}

unsafe extern "C" {
    fn oracle_output_start_stop_encoders_layout(out: *mut usize);
    fn oracle_output_start_stop_encoders_run(fns: *const Fns, input: *const Input, run: *mut Run);
    fn oracle_output_start_stop_encoders_mutants() -> u32;
    fn oracle_output_start_stop_encoders_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

static RUST: Fns = Fns {
    fns: [
        obs_output_start_audio_encoders,
        obs_output_start_video_encoders,
        obs_output_stop_audio_encoders,
        obs_output_stop_video_encoders,
    ],
};

fn run(fns: *const Fns, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the function runs on
    // this thread over its stand-ins.
    unsafe { oracle_output_start_stop_encoders_run(fns, input, &raw mut out) };
    out
}

fn original(input: &Input) -> Run {
    run(core::ptr::null(), input)
}

fn rust(input: &Input) -> Run {
    run(&raw const RUST, input)
}

fn mutant(index: u32, input: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_start_stop_encoders_mutant_run(index, input, &raw mut out) };
    out
}

fn input(func: u8, cb: u8, audio_mask: u32, video_mask: u32) -> Input {
    Input {
        audio_mask,
        video_mask,
        func,
        cb,
        pad: [0; 6],
    }
}

/// Every function and callback (NULL included), every pattern of the
/// function's own slots, the other array empty or full.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for func in [START_AUDIO, START_VIDEO, STOP_AUDIO, STOP_VIDEO] {
        let video = func == START_VIDEO || func == STOP_VIDEO;
        let (own_all, other_all) = if video {
            (VIDEO_ALL, AUDIO_ALL)
        } else {
            (AUDIO_ALL, VIDEO_ALL)
        };
        for cb in 0..4 {
            for own in 0..=own_all {
                for other in [0, other_all] {
                    let (audio, video_mask) = if video { (other, own) } else { (own, other) };
                    out.push(input(func, cb, audio, video_mask));
                }
            }
        }
    }
    out
}

fn steps(run: &Run) -> Vec<(u32, u32, u64)> {
    run.entries().iter().map(|e| (e.op, e.ok, e.arg)).collect()
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 3];
    // SAFETY: three slots.
    unsafe { oracle_output_start_stop_encoders_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Run>());
    assert_eq!(out[2], size_of::<Fns>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}");
        assert_eq!(rust(&case), c, "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    // Audio slots 0 and 2, callback 1: two starts in order, video untouched.
    let c = original(&input(START_AUDIO, 1, 0b101, VIDEO_ALL));
    assert_eq!(steps(&c), [(START, 1, 0x100), (START, 1, 0x102)]);
    // Video slot 9 only, the NULL callback passed through to the stop.
    let c = original(&input(STOP_VIDEO, 3, AUDIO_ALL, 1 << 9));
    assert_eq!(steps(&c), [(STOP, 1, 0x319)]);
    // No encoders: no call.
    assert_eq!(original(&input(STOP_AUDIO, 0, 0, VIDEO_ALL)).log_count, 0);
    // Every audio slot.
    assert_eq!(original(&input(START_AUDIO, 2, AUDIO_ALL, 0)).log_count, 6);
    assert_eq!(original(&input(START_VIDEO, 2, 0, VIDEO_ALL)).log_count, 10);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_start_stop_encoders_mutants() };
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
        func in 0u8..4,
        cb in 0u8..4,
        audio_mask in any::<u32>(),
        video_mask in any::<u32>(),
    ) {
        let case = input(func, cb, audio_mask, video_mask);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
