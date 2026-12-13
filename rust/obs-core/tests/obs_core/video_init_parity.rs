//! Tier 3 for `libobs/obs-video-init.c.h` (#6475): the original C and the
//! Rust shims of `obs_core::video_init` on one fixture (`oracle/video_init.c`).
//!
//! The field adapters are the real ones, included from libobs, so both sides
//! reach the same `struct obs_core`: the main canvas reset, the remaining
//! canvases, the graphics thread, the `video_reset` signal, the mix walk under
//! its lock and the join. Every step that leaves the module is a recording
//! double the two sides reach through the same name, so the log of effects
//! compares exactly: the steps in order with the answer each gave, the two
//! intervals written to the core, the code the initialize returns and
//! `thread_initialized` after the call.
//!
//! The fixture lists no mix, so the teardown's walk is the lock, the read and
//! the unlock, and the join is a double: no thread is created and no
//! `video_t`, canvas or signal handler is dereferenced. Three mutants of the C
//! side (a dropped signal, the two canvas steps swapped, a failed thread
//! hidden) show the probes see the steps they cover.
use core::ffi::{CStr, c_char, c_int, c_void};
use std::sync::MutexGuard;

use super::video_reset_repoint_parity::LOCK;

/// `struct vi_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    fps_num: u32,
    fps_den: u32,
    main_canvas_ok: u32,
    canvases_ok: u32,
    /// `obs_host_create_graphics_thread()`'s answer: 0 created it.
    create_thread: i32,
    /// `thread_initialized` before the call; only the teardown reads it.
    thread_initialized: u32,
}

impl Case {
    /// An initialize that takes every step: both canvas resets answer, the
    /// thread is created and the signal is emitted.
    const OK: Self = Self {
        fps_num: 60,
        fps_den: 1,
        main_canvas_ok: 1,
        canvases_ok: 1,
        create_thread: 0,
        thread_initialized: 0,
    };

    fn without(&self, change: impl FnOnce(&mut Self)) -> Self {
        let mut case = *self;
        change(&mut case);
        case
    }
}

unsafe extern "C" {
    fn oracle_vi_arm(case: *const Case);
    fn oracle_vi_free();
    fn oracle_vi_info() -> *const c_void;
    fn oracle_vi_init_c() -> c_int;
    fn oracle_vi_init_c_mutant(which: c_int) -> c_int;
    fn oracle_vi_stop_c();
    fn oracle_vi_trace() -> *const c_char;
    fn oracle_vi_overflowed() -> bool;
    fn oracle_vi_frame_interval_ns() -> u64;
    fn oracle_vi_half_frame_interval_ns() -> u64;
    fn oracle_vi_thread_initialized() -> bool;

    fn obs_init_video(ovi: *mut c_void) -> c_int;
    fn stop_video();
}

/// What one run left behind: the code (none for the teardown), the whole
/// effect log, the two intervals the run wrote and the flag after it.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    code: Option<i32>,
    trace: String,
    frame_ns: u64,
    half_frame_ns: u64,
    thread_initialized: bool,
}

fn observe(code: Option<i32>) -> Run {
    // SAFETY: the fixture is armed on this thread by the caller.
    unsafe {
        assert!(
            !oracle_vi_overflowed(),
            "the oracle's effect log overflowed"
        );
        Run {
            code,
            trace: CStr::from_ptr(oracle_vi_trace())
                .to_string_lossy()
                .into_owned(),
            frame_ns: oracle_vi_frame_interval_ns(),
            half_frame_ns: oracle_vi_half_frame_interval_ns(),
            thread_initialized: oracle_vi_thread_initialized(),
        }
    }
}

/// The C original over its own copy of the caller's struct.
fn c_init(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vi_arm(case);
        observe(Some(oracle_vi_init_c()))
    }
}

/// The Rust shim over the same caller's struct, which the oracle keeps.
fn shim_init(case: &Case) -> Run {
    // SAFETY: as in `c_init`; `obs_init_video` takes the caller's struct the
    // C original took.
    unsafe {
        oracle_vi_arm(case);
        observe(Some(obs_init_video(oracle_vi_info().cast_mut())))
    }
}

fn c_stop(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vi_arm(case);
        oracle_vi_stop_c();
        observe(None)
    }
}

fn shim_stop(case: &Case) -> Run {
    // SAFETY: as in `c_stop`; the shim stops the same fixture.
    unsafe {
        oracle_vi_arm(case);
        stop_video();
        observe(None)
    }
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

/// Every step, every failure and a few frame rates.
fn init_cases() -> Vec<(&'static str, Case)> {
    vec![
        ("the whole initialize", Case::OK),
        (
            "a frame rate of 30000/1001",
            Case::OK.without(|c| {
                c.fps_num = 30_000;
                c.fps_den = 1001;
            }),
        ),
        (
            "a main canvas that fails",
            Case::OK.without(|c| c.main_canvas_ok = 0),
        ),
        (
            "a remaining canvas that fails",
            Case::OK.without(|c| c.canvases_ok = 0),
        ),
        (
            "a thread that fails",
            Case::OK.without(|c| c.create_thread = -4),
        ),
    ]
}

/// The teardown with and without a thread to join.
fn stop_cases() -> Vec<(&'static str, Case)> {
    vec![
        (
            "a thread to join",
            Case::OK.without(|c| c.thread_initialized = 1),
        ),
        ("no thread to join", Case::OK),
    ]
}

#[test]
fn every_initialize_matches_c() {
    let _guard = lock();
    for (name, case) in init_cases() {
        let c = c_init(&case);
        assert_eq!(c, shim_init(&case), "{name}");
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vi_free() };
}

#[test]
fn every_stop_matches_c() {
    let _guard = lock();
    for (name, case) in stop_cases() {
        let c = c_stop(&case);
        assert_eq!(c, shim_stop(&case), "{name}");
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vi_free() };
}

/// A probe that compares two empty logs would pass on any regression, so the
/// success case must show the steps it claims to cover.
#[test]
fn the_success_log_shows_every_step_it_covers() {
    let _guard = lock();
    let run = c_init(&Case::OK);
    for expected in [
        "main_canvas =same",
        "fps 60 / 1 ok",
        "canvases ok",
        "thread 0",
        "signal =same video_reset",
    ] {
        assert!(run.trace.contains(expected), "{expected} in {}", run.trace);
    }
    assert_eq!(run.code, Some(0));
    assert_eq!((run.frame_ns, run.half_frame_ns), (16_666_666, 8_333_333));
    assert!(run.thread_initialized);
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vi_free() };
}

/// The two intervals are the original's `util_mul_div64()` of the caller's
/// frame rate, for the rates a capture card actually reports.
#[test]
fn the_intervals_match_the_frame_rate() {
    let _guard = lock();
    let rates = [
        (60u32, 1u32, 16_666_666u64, 8_333_333u64),
        (30_000, 1001, 33_366_666, 16_683_333),
        (24_000, 1001, 41_708_333, 20_854_166),
    ];
    for (num, den, frame, half) in rates {
        let case = Case::OK.without(|c| {
            c.fps_num = num;
            c.fps_den = den;
        });
        let c = c_init(&case);
        assert_eq!((c.frame_ns, c.half_frame_ns), (frame, half), "{num}/{den}");
        assert_eq!(c, shim_init(&case), "{num}/{den}");
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vi_free() };
}

/// The first step that fails ends the initialize, as the original's early
/// returns do.
#[test]
fn a_failing_step_ends_the_initialize() {
    let _guard = lock();
    let run = c_init(&Case::OK.without(|c| c.main_canvas_ok = 0));
    assert_eq!(run.code, Some(-1));
    for absent in ["canvases", "thread", "signal"] {
        assert!(!run.trace.contains(absent), "{absent} in {}", run.trace);
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vi_free() };
}

/// The join is taken only when the flag says the host created the thread, and
/// it clears the flag.
#[test]
fn the_join_runs_only_with_a_created_thread() {
    let _guard = lock();
    let joined = c_stop(&Case::OK.without(|c| c.thread_initialized = 1));
    assert!(joined.trace.contains("join"));
    assert!(!joined.thread_initialized);
    let idle = c_stop(&Case::OK);
    assert!(!idle.trace.contains("join"));
    assert!(!idle.thread_initialized);
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vi_free() };
}

/// Each mutant breaks one compared item and must be seen: the dropped signal
/// and the swapped steps are the log, the hidden failure is the code and the
/// flag.
#[test]
fn mutants_are_seen() {
    let _guard = lock();
    let mutants = [
        (1, Case::OK),
        (2, Case::OK),
        (3, Case::OK.without(|c| c.create_thread = -4)),
    ];
    for (which, case) in mutants {
        let real = c_init(&case);
        // SAFETY: the fixture is this thread's; the mutant answers the same
        // caller's struct as the original.
        let mutant = unsafe {
            oracle_vi_arm(&case);
            observe(Some(oracle_vi_init_c_mutant(which)))
        };
        assert_ne!(mutant, real, "mutant {which} not seen");
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vi_free() }
}
