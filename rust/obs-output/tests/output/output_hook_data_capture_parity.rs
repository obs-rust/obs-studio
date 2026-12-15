//! Tier 3 (#6917): the verbatim C `hook_data_capture()` against the Rust
//! export `obs_output_hook_data_capture()`, over the same real-layout output
//! with scripted flags, `delay_sec`, `delay_flags` and `preserve_active()`.
//! The export runs the production adapter; recording stand-ins for the
//! interleave mutex, the packet reset, the `delay_active` atomic, the log
//! line and the encoder and raw starts log each step with its arguments
//! (which callback, whether the rest are the output's own, the delay fields
//! the atomic publishes, the logged delay and preserve word) and whether the
//! mutex was held and `delay_active` set when it ran. The logs and the
//! delay fields afterwards must match. Planted mutants of the original run
//! through the same fixture and must be caught. No intentional differences.
use core::ffi::c_void;
use obs_output::ffi::output_hook_data_capture::obs_output_hook_data_capture;
use proptest::prelude::*;

type HookFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 16;
const LOCK: u32 = 1;
const UNLOCK: u32 = 2;
const RESET: u32 = 3;
const SET_BOOL: u32 = 4;
const LOG: u32 = 5;
const START_AUDIO: u32 = 6;
const START_VIDEO: u32 = 7;
const START_RAW_VIDEO: u32 = 8;
const START_RAW_AUDIO: u32 = 9;

const OBS_OUTPUT_VIDEO: u32 = 1 << 0;
const OBS_OUTPUT_AUDIO: u32 = 1 << 1;
const OBS_OUTPUT_ENCODED: u32 = 1 << 2;
const OBS_OUTPUT_SERVICE: u32 = 1 << 3;
const OBS_OUTPUT_MULTI_TRACK: u32 = 1 << 4;
const OBS_OUTPUT_CAN_PAUSE: u32 = 1 << 5;

/// `struct ohdc_input` of `oracle/output_hook_data_capture.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    flags: u32,
    delay_sec: u32,
    delay_flags: u32,
    preserve: u32,
}

/// `struct ohdc_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u32,
    locked: u32,
    delay_active: u32,
    pad: u32,
    value: u64,
}

/// `struct ohdc_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    delay_active: u32,
    delay_callback: u32,
    delay_cur_flags: u32,
    active_delay_ns: u64,
    log: [Entry; LOG_MAX],
}

impl Run {
    fn entries(&self) -> &[Entry] {
        let n = usize::try_from(self.log_count).unwrap().min(LOG_MAX);
        &self.log[..n]
    }
    fn steps(&self) -> Vec<(u32, u32)> {
        self.entries().iter().map(|e| (e.op, e.arg)).collect()
    }
}

unsafe extern "C" {
    fn oracle_output_hook_data_capture_layout(out: *mut usize);
    fn oracle_output_hook_data_capture_run(fun: Option<HookFn>, input: *const Input, run: *mut Run);
    fn oracle_output_hook_data_capture_mutants() -> u32;
    fn oracle_output_hook_data_capture_mutant_run(index: u32, input: *const Input, run: *mut Run);
}

fn input(flags: u32, delay_sec: u32, delay_flags: u32, preserve: bool) -> Input {
    Input {
        flags,
        delay_sec,
        delay_flags,
        preserve: u32::from(preserve),
    }
}

fn run(fun: Option<HookFn>, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the function runs on this
    // thread over its stand-ins.
    unsafe { oracle_output_hook_data_capture_run(fun, case, &raw mut out) };
    out
}

fn original(case: &Input) -> Run {
    run(None, case)
}

fn rust(case: &Input) -> Run {
    run(Some(obs_output_hook_data_capture), case)
}

fn mutant(index: u32, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_hook_data_capture_mutant_run(index, case, &raw mut out) };
    out
}

const DELAYS: [u32; 5] = [0, 1, 20, 4_294_967, u32::MAX];
const EXTRA_FLAGS: [u32; 3] = [
    0,
    OBS_OUTPUT_SERVICE | OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_CAN_PAUSE,
    0xffff_fff8,
];
const DELAY_FLAGS: [u32; 3] = [0, 1, 0xdead_beef];

/// Every combination of the three flags that matter, three extra-bit
/// patterns, five delays, three `delay_flags` and both preserve answers.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for bits in 0..8u32 {
        for extra in EXTRA_FLAGS {
            for delay in DELAYS {
                for delay_flags in DELAY_FLAGS {
                    for preserve in [false, true] {
                        out.push(input(bits | extra, delay, delay_flags, preserve));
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
    unsafe { oracle_output_hook_data_capture_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Entry>());
    assert_eq!(out[2], size_of::<Run>());
}

#[test]
fn rust_matches_the_original_over_the_grid() {
    for case in grid() {
        let c = original(&case);
        assert!(c.entries().iter().all(|e| e.ok == 1), "{case:?}: {c:?}");
        assert_eq!(rust(&case), c, "{case:?}");
    }
}

#[test]
fn the_original_steps_are_what_tier_1_expects() {
    let all = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED;
    // Encoded with video and audio and a delay: the reset under the mutex,
    // the delay armed with interleave_packets, the line, then process_delay
    // for the audio, then the video.
    let c = original(&input(all, 20, 7, true));
    assert_eq!(
        c.steps(),
        [
            (LOCK, 0),
            (RESET, 0),
            (UNLOCK, 0),
            (SET_BOOL, 0x12),
            (LOG, 20),
            (START_AUDIO, 1),
            (START_VIDEO, 1),
        ]
    );
    assert_eq!(c.log[1].locked, 1);
    assert_eq!((c.log[3].value, c.log[3].delay_active), (20_000_000_000, 0));
    assert_eq!((c.log[4].value, c.log[4].delay_active), (1, 1));
    assert_eq!(
        (
            c.delay_active,
            c.delay_callback,
            c.delay_cur_flags,
            c.active_delay_ns
        ),
        (1, 2, 7, 20_000_000_000)
    );
    // No delay: interleave_packets with both, the default with one; the
    // delay fields untouched.
    let c = original(&input(all, 0, 7, false));
    assert_eq!(c.steps()[3..], [(START_AUDIO, 2), (START_VIDEO, 2)]);
    assert_eq!(
        (c.delay_active, c.delay_callback, c.delay_cur_flags),
        (0, 0x20, !7)
    );
    let c = original(&input(OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED, 1, 0, false));
    assert_eq!(
        c.steps()[3..],
        [(SET_BOOL, 0x13), (LOG, 1), (START_VIDEO, 1)]
    );
    assert_eq!(c.log[4].value, 0);
    // Raw: the raw video with its callback, then the raw audio; no lock, no
    // delay.
    let c = original(&input(OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO, 20, 0, true));
    assert_eq!(c.steps(), [(START_RAW_VIDEO, 1), (START_RAW_AUDIO, 0)]);
    assert_eq!(c.delay_active, 0);
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_hook_data_capture_mutants() };
    assert_eq!(count, 14);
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
        flags in any::<u32>(),
        delay_sec in prop_oneof![Just(0u32), any::<u32>()],
        delay_flags in any::<u32>(),
        preserve in any::<bool>(),
    ) {
        let case = input(flags, delay_sec, delay_flags, preserve);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
