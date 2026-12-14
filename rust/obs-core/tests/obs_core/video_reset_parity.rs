//! Tier 3 for `libobs/obs-video-reset.c.h` (#6469): the original C and the
//! Rust shims of `obs_core::video_reset` on one fixture
//! (`oracle/video_reset.c`).
//!
//! The field adapters are the real ones, included from libobs, so both sides
//! read the same `struct obs_core`: the graphics field, the five video steps
//! and the `core_video_release` signal. Every step that leaves the module is a
//! recording double the two sides reach through the same adapter, so the log
//! of effects compares exactly: the steps in order, the code each answers, the
//! two `blog()` lines with their level and text, the code the reset returns
//! and the caller's struct after the alignment.
//!
//! The six re-pointing helpers of #6468 run over an empty fixture — no mix,
//! canvas, output or encoder — so they have nothing to do here; their bodies
//! and their order are #6468's Tier 3 and this module's Tier 1, which logs
//! every one of them. Three mutants of the C side (a dropped signal, two steps
//! swapped, a failed video initialize hidden) show the probes see the steps
//! they cover.
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use std::sync::MutexGuard;

use obs_media_io::video_io::VideoFormat;

use super::video_reset_repoint_parity::LOCK;

/// `struct vr_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    core_present: u32,
    video_active: u32,
    graphics_present: u32,
    init_graphics: i32,
    init_video: i32,
    base_width: u32,
    base_height: u32,
    output_width: u32,
    output_height: u32,
    fps_num: u32,
    fps_den: u32,
    /// A C `enum video_format` value.
    format: i32,
    /// A C `enum video_colorspace` value.
    colorspace: i32,
    /// A C `enum video_range_type` value.
    range: i32,
    /// A C `enum obs_scale_type` value.
    scale_type: i32,
}

impl Case {
    /// A reset that passes every gate and takes every step: a device already
    /// there, a video initialize that answers success, and sizes that the
    /// alignment changes.
    const OK: Self = Self {
        core_present: 1,
        video_active: 0,
        graphics_present: 1,
        init_graphics: 0,
        init_video: 0,
        base_width: 1920,
        base_height: 1080,
        output_width: 1923,
        output_height: 1083,
        fps_num: 60,
        fps_den: 1,
        format: VideoFormat::I420 as i32,
        colorspace: 1,
        range: 0,
        scale_type: 2,
    };

    fn without(&self, change: impl FnOnce(&mut Self)) -> Self {
        let mut case = *self;
        change(&mut case);
        case
    }
}

unsafe extern "C" {
    fn oracle_vr_arm(case: *const Case);
    fn oracle_vr_reset_free();
    fn oracle_vr_info() -> *const c_void;
    fn oracle_vr_reset_c() -> c_int;
    fn oracle_vr_reset_c_mutant(which: c_int) -> c_int;
    fn oracle_vr_trace() -> *const c_char;
    fn oracle_vr_overflowed() -> bool;
    fn oracle_vr_output_width() -> u32;
    fn oracle_vr_output_height() -> u32;
    fn oracle_vr_graphics_present() -> bool;
    fn oracle_vr_reset_unlocked() -> bool;

    fn obs_reset_video(ovi: *mut c_void) -> c_int;
    fn oracle_vr_reset_c_null() -> c_int;
}

/// What one run left behind: the code, the whole effect log, the caller's
/// struct after the alignment and the device the steps created.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    code: i32,
    trace: String,
    output_width: u32,
    output_height: u32,
    graphics_present: bool,
}

fn observe(code: i32) -> Run {
    // SAFETY: reads the core's mutex only; the caller's `lock()` keeps the
    // fixture alive until the thread ends.
    let unlocked = std::thread::spawn(|| unsafe { oracle_vr_reset_unlocked() })
        .join()
        .expect("the probe thread");
    assert!(unlocked, "the run left the reset mutex locked");
    // SAFETY: the fixture is armed on this thread by the caller.
    unsafe {
        assert!(
            !oracle_vr_overflowed(),
            "the oracle's effect log overflowed"
        );
        Run {
            code,
            trace: CStr::from_ptr(oracle_vr_trace())
                .to_string_lossy()
                .into_owned(),
            output_width: oracle_vr_output_width(),
            output_height: oracle_vr_output_height(),
            graphics_present: oracle_vr_graphics_present(),
        }
    }
}

/// The C original over its own copy of the caller's struct.
fn c_run(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vr_arm(case);
        observe(oracle_vr_reset_c())
    }
}

/// The Rust shim over the same caller's struct, which the oracle keeps.
fn shim_run(case: &Case) -> Run {
    // SAFETY: as in `c_run`; `obs_reset_video` takes the caller's struct the
    // C original took.
    unsafe {
        oracle_vr_arm(case);
        observe(obs_reset_video(oracle_vr_info().cast_mut()))
    }
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

/// Every gate, every failure and both branches of the graphics device.
fn cases() -> Vec<(&'static str, Case)> {
    vec![
        ("no core", Case::OK.without(|c| c.core_present = 0)),
        ("video active", Case::OK.without(|c| c.video_active = 1)),
        // The core lists no output, so the starting gate always answers false
        // here; its refusal is Tier 1's.
        ("no output size", Case::OK.without(|c| c.output_width = 0)),
        ("no base size", Case::OK.without(|c| c.base_width = 0)),
        ("no frame interval", Case::OK.without(|c| c.fps_den = 0)),
        ("no device", Case::OK.without(|c| c.graphics_present = 0)),
        (
            "a device that fails",
            Case::OK.without(|c| {
                c.graphics_present = 0;
                c.init_graphics = -5;
            }),
        ),
        (
            "a video that fails",
            Case::OK.without(|c| c.init_video = -7),
        ),
        (
            "a format that is not YUV",
            Case::OK.without(|c| c.format = VideoFormat::Rgba as i32),
        ),
        ("the whole reset", Case::OK),
    ]
}

#[test]
fn every_case_matches_c() {
    let _guard = lock();
    for (name, case) in cases() {
        let c = c_run(&case);
        assert_eq!(c, shim_run(&case), "{name}");
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vr_reset_free() };
}

/// A probe that compares two empty logs would pass on any regression, so the
/// success case must show the steps it claims to cover.
#[test]
fn the_success_log_shows_every_step_it_covers() {
    let _guard = lock();
    let run = c_run(&Case::OK);
    for expected in [
        "signal",
        "stop_video",
        "free_canvas_mixes",
        "free_video",
        "size 1920 1082",
        "video settings reset:",
        "base resolution:   1920x1080",
        "output resolution: 1920x1082",
        "downscale filter:  Bicubic",
        "fps:               60/1",
        "format:            I420",
        "YUV mode:          Rec. 601/Partial",
    ] {
        assert!(run.trace.contains(expected), "{expected} in {}", run.trace);
    }
    assert_eq!(run.code, 0);
    assert_eq!((run.output_width, run.output_height), (1920, 1082));
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vr_reset_free() };
}

#[test]
fn a_refused_gate_leaves_the_caller_struct_alone() {
    let _guard = lock();
    let case = Case::OK.without(|c| c.core_present = 0);
    let run = c_run(&case);
    assert_eq!(run.code, -1);
    assert_eq!((run.output_width, run.output_height), (1923, 1083));
    assert!(!run.trace.contains("stop_video"));
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vr_reset_free() };
}

/// Each mutant breaks one compared item and must be seen: the dropped signal
/// and the swapped steps are the log, the hidden failure is the code.
#[test]
fn mutants_are_seen() {
    let _guard = lock();
    let mutants = [
        (1, Case::OK),
        (2, Case::OK),
        (3, Case::OK.without(|c| c.init_video = -7)),
    ];
    for (which, case) in mutants {
        let real = c_run(&case);
        // SAFETY: the fixture is this thread's; the mutant answers the same
        // caller's struct as the original.
        let mutant = unsafe {
            oracle_vr_arm(&case);
            observe(oracle_vr_reset_c_mutant(which))
        };
        assert_ne!(mutant, real, "mutant {which} not seen");
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vr_reset_free() }
}

/// The Rust shim never reads the caller's struct before its output-size gate,
/// as the original never did: a null one reaches the code instead of a fault.
#[test]
fn a_null_caller_struct_is_refused_by_the_gates_before_it_is_read() {
    let _guard = lock();
    let refusals = [
        Case::OK.without(|c| c.core_present = 0),
        Case::OK.without(|c| c.video_active = 1),
    ];
    for case in refusals {
        // SAFETY: every gate that could read the struct refuses first.
        let shim = unsafe {
            oracle_vr_arm(&case);
            obs_reset_video(ptr::null_mut())
        };
        // SAFETY: as above, for the C original over the same case.
        let c = unsafe {
            oracle_vr_arm(&case);
            oracle_vr_reset_c_null()
        };
        assert_eq!(shim, c);
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vr_reset_free() }
}
