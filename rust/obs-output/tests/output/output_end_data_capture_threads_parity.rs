//! Tier 3 (#6862): the verbatim C `end_data_capture_thread()`,
//! `shutdown_unstarted_encoders()` and `shutdown_unstarted_encoders_thread()`
//! against the Rust `work_with()`, over the same real-layout output with
//! scripted flags, delay and encoder slots. It runs the production adapter; the
//! last step, which is the thread owner's in libobs (#7705), is the oracle's
//! store of the C's flag. Recording stand-ins for the encoder
//! and raw stops, the service, the delay cleanup, the two atomics, the
//! "deactivate" signal, the stopping event and the slot shutdowns log each
//! step with its arguments (which callback, which slot, whether the rest are
//! the output's own) and the output's `active` and
//! `end_data_capture_thread_active` when it ran. The logs, both atomics
//! afterwards and the return value must match. Planted mutants of the
//! originals run through the same fixture and must be caught. No
//! intentional differences.
//!
//! Intentional difference (#7927): with a state, the end thread may send the
//! "stop" that a stop waits for, before the stopping event. The outputs here
//! have none, and end as in the C.
use core::ffi::c_void;
use obs_output::ffi::output_end_data_capture_threads::{Work, work_with};
use proptest::prelude::*;

type ThreadFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type ShutdownFn = unsafe extern "C" fn(*mut c_void);

const LOG_MAX: usize = 24;
const STOP_VIDEO: u32 = 1;
const STOP_AUDIO: u32 = 2;
const STOP_RAW_VIDEO: u32 = 3;
const STOP_RAW_AUDIO: u32 = 4;
const DEACTIVATE_SERVICE: u32 = 5;
const CLEANUP_DELAY: u32 = 6;
const SET_BOOL: u32 = 7;
const SIGNAL: u32 = 8;
const EVENT: u32 = 9;
const SHUTDOWN: u32 = 10;

const END_THREAD: u32 = 0;
const SHUTDOWN_ONLY: u32 = 1;
const SHUTDOWN_THREAD: u32 = 2;

const OBS_OUTPUT_VIDEO: u32 = 1 << 0;
const OBS_OUTPUT_AUDIO: u32 = 1 << 1;
const OBS_OUTPUT_ENCODED: u32 = 1 << 2;
const OBS_OUTPUT_SERVICE: u32 = 1 << 3;
const OBS_OUTPUT_MULTI_TRACK: u32 = 1 << 4;
const OBS_OUTPUT_CAN_PAUSE: u32 = 1 << 5;

const VIDEO_SLOTS: u32 = 10;
const AUDIO_SLOTS: u32 = 6;

/// `struct oect_input` of `oracle/output_end_data_capture_threads.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Input {
    flags: u32,
    mode: u32,
    active_delay_ns: u64,
    video_mask: u32,
    audio_mask: u32,
}

/// `struct oect_entry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    op: u32,
    ok: u32,
    arg: u32,
    active: u32,
    thread_active: u32,
    pad: u32,
}

/// `struct oect_run`, compared field by field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Run {
    log_count: u32,
    active: u32,
    thread_active: u32,
    ret_null: u32,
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

/// `struct oect_fns`.
#[repr(C)]
struct Fns {
    end_thread: ThreadFn,
    shutdown: ShutdownFn,
    shutdown_thread: ThreadFn,
}

unsafe extern "C" {
    fn oracle_output_end_data_capture_threads_layout(out: *mut usize);
    fn oracle_output_end_data_capture_threads_run(
        fns: *const Fns,
        input: *const Input,
        run: *mut Run,
    );
    fn oracle_output_end_data_capture_threads_finished(output: *mut c_void);
    fn oracle_output_end_data_capture_threads_mutants() -> u32;
    fn oracle_output_end_data_capture_threads_mutant_run(
        index: u32,
        input: *const Input,
        run: *mut Run,
    );
}

unsafe extern "C" fn end_thread(output: *mut c_void) -> *mut c_void {
    // SAFETY: the oracle's output.
    unsafe {
        work_with(output, Work::End, || {
            oracle_output_end_data_capture_threads_finished(output);
        });
    }
    core::ptr::null_mut()
}

/// The thread without its last step.
unsafe extern "C" fn shutdown(output: *mut c_void) {
    // SAFETY: as in `end_thread`.
    unsafe { work_with(output, Work::Shutdown, || ()) };
}

unsafe extern "C" fn shutdown_thread(output: *mut c_void) -> *mut c_void {
    // SAFETY: as in `end_thread`.
    unsafe {
        work_with(output, Work::Shutdown, || {
            oracle_output_end_data_capture_threads_finished(output);
        });
    }
    core::ptr::null_mut()
}

static RUST: Fns = Fns {
    end_thread,
    shutdown,
    shutdown_thread,
};

fn input(flags: u32, mode: u32, active_delay_ns: u64, video_mask: u32, audio_mask: u32) -> Input {
    Input {
        flags,
        mode,
        active_delay_ns,
        video_mask,
        audio_mask,
    }
}

fn run(fns: *const Fns, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: the oracle builds the output itself; the functions run on this
    // thread over its stand-ins.
    unsafe { oracle_output_end_data_capture_threads_run(fns, case, &raw mut out) };
    out
}

fn original(case: &Input) -> Run {
    run(core::ptr::null(), case)
}

fn rust(case: &Input) -> Run {
    run(&raw const RUST, case)
}

fn mutant(index: u32, case: &Input) -> Run {
    let mut out = Run::default();
    // SAFETY: as for `run`; the index is below the oracle's count.
    unsafe { oracle_output_end_data_capture_threads_mutant_run(index, case, &raw mut out) };
    out
}

const DELAYS: [u64; 4] = [0, 1, 20_000_000_000, u64::MAX];
const EXTRA_FLAGS: [u32; 3] = [
    0,
    OBS_OUTPUT_MULTI_TRACK | OBS_OUTPUT_CAN_PAUSE,
    0xffff_ffff,
];
const MASKS: [(u32, u32); 6] = [
    (0, 0),
    (1, 1),
    (0x3ff, 0x3f),
    (0x201, 0x21),
    (0x0aa, 0x15),
    (0x200, 0),
];

/// Every flag word over the four bits that matter, three extra-bit
/// patterns, four delays and six slot layouts, for each function; plus
/// every video layout and every audio layout for the two shutdowns.
fn grid() -> Vec<Input> {
    let mut out = Vec::new();
    for bits in 0..16u32 {
        for extra in EXTRA_FLAGS {
            for delay in DELAYS {
                for (video, audio) in MASKS {
                    for mode in [END_THREAD, SHUTDOWN_ONLY, SHUTDOWN_THREAD] {
                        out.push(input(bits | extra, mode, delay, video, audio));
                    }
                }
            }
        }
    }
    for mode in [SHUTDOWN_ONLY, SHUTDOWN_THREAD] {
        for video in 0..(1u32 << VIDEO_SLOTS) {
            out.push(input(OBS_OUTPUT_ENCODED, mode, 0, video, 0x15));
        }
        for audio in 0..(1u32 << AUDIO_SLOTS) {
            out.push(input(OBS_OUTPUT_ENCODED, mode, 0, 0x155, audio));
        }
    }
    out
}

#[test]
fn layout_matches_c() {
    let mut out = [0usize; 6];
    // SAFETY: six slots.
    unsafe { oracle_output_end_data_capture_threads_layout(out.as_mut_ptr()) };
    assert_eq!(out[0], size_of::<Input>());
    assert_eq!(out[1], size_of::<Entry>());
    assert_eq!(out[2], size_of::<Run>());
    assert_eq!(out[3], size_of::<Fns>());
    assert_eq!(out[4], usize::try_from(VIDEO_SLOTS).unwrap());
    assert_eq!(out[5], usize::try_from(AUDIO_SLOTS).unwrap());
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
    let all = OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED | OBS_OUTPUT_SERVICE;
    // Encoded with video and audio, a delay, a service: process_delay.
    let c = original(&input(all, END_THREAD, 1, 0, 0));
    assert_eq!(
        c.steps(),
        [
            (STOP_VIDEO, 1),
            (STOP_AUDIO, 1),
            (DEACTIVATE_SERVICE, 0),
            (CLEANUP_DELAY, 0),
            (SET_BOOL, 1),
            (SIGNAL, 0),
            (EVENT, 0),
            (SET_BOOL, 2),
        ]
    );
    // `active` cleared before "deactivate", the thread flag last.
    assert_eq!((c.log[4].active, c.log[5].active), (1, 0));
    assert_eq!((c.log[6].thread_active, c.log[7].thread_active), (1, 1));
    assert_eq!((c.active, c.thread_active, c.ret_null), (0, 0, 1));
    // No delay: interleave_packets with both, the default with one.
    let c = original(&input(all & !OBS_OUTPUT_SERVICE, END_THREAD, 0, 0, 0));
    assert_eq!(c.steps()[..2], [(STOP_VIDEO, 2), (STOP_AUDIO, 2)]);
    let c = original(&input(
        OBS_OUTPUT_AUDIO | OBS_OUTPUT_ENCODED,
        END_THREAD,
        0,
        0,
        0,
    ));
    assert_eq!(c.steps()[..1], [(STOP_AUDIO, 3)]);
    // Raw: the raw video with its callback, then the raw audio.
    let c = original(&input(
        OBS_OUTPUT_VIDEO | OBS_OUTPUT_AUDIO,
        END_THREAD,
        5,
        0,
        0,
    ));
    assert_eq!(
        c.steps()[..3],
        [(STOP_RAW_VIDEO, 1), (STOP_RAW_AUDIO, 0), (CLEANUP_DELAY, 0)]
    );
    // Shutdown: set slots only, video before audio; the thread clears its
    // flag after.
    let c = original(&input(0, SHUTDOWN_THREAD, 0, 0x201, 0x21));
    assert_eq!(
        c.steps(),
        [
            (SHUTDOWN, 0x100),
            (SHUTDOWN, 0x109),
            (SHUTDOWN, 0),
            (SHUTDOWN, 5),
            (SET_BOOL, 2),
        ]
    );
    assert_eq!((c.active, c.thread_active, c.ret_null), (1, 0, 1));
    let c = original(&input(0, SHUTDOWN_ONLY, 0, 0x201, 0x21));
    assert_eq!(c.log_count, 4);
    assert_eq!((c.active, c.thread_active), (1, 1));
}

#[test]
fn every_planted_mutant_is_caught() {
    // SAFETY: no arguments.
    let count = unsafe { oracle_output_end_data_capture_threads_mutants() };
    assert_eq!(count, 13);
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
        mode in 0u32..3,
        active_delay_ns in prop_oneof![Just(0u64), any::<u64>()],
        video_mask in 0u32..(1 << VIDEO_SLOTS),
        audio_mask in 0u32..(1 << AUDIO_SLOTS),
    ) {
        let case = input(flags, mode, active_delay_ns, video_mask, audio_mask);
        prop_assert_eq!(rust(&case), original(&case));
    }
}
