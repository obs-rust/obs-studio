//! Tier 3 for `libobs/obs-video-mix-init.c.h` (#7097): the original C and the
//! Rust safe core of `obs_core::video_mix_init` on one fixture
//! (`oracle/video_mix_init.c`).
//!
//! The C reference is the verbatim original, included by the oracle, so it
//! reads a real `struct obs_core`, a real `struct obs_canvas` and a real
//! `struct obs_core_video_mix`. The Rust side runs the safe core's
//! `create_video_mix` over a host whose every step is the oracle's export of
//! the same name, so both runs take the same recording doubles on the same
//! fixture: the two mutex marks, `make_video_info` and the copy of the caller's
//! info into the mix, the mix lock, the count read and the frame-rate share
//! (skipped, with no main canvas read, above a zero count), the stored
//! conversion flag, the cleared activity flags, the matrix, the video output
//! open and its code, the encoder mutex, lifecycle mutex and teardown condition
//! variable, the tearing-down reset, the graphics context, the conversion and
//! mix textures, and every unwind step of every failure, the allocation first
//! and the free last.
//!
//! Compared: the whole effect log (every read of the core traced too), whether
//! a mix came back, and the mix's state after the run — its copied info, its
//! stored conversion flag, its activity and tearing-down flags, its video
//! pointer, the main mix's frame rate and whether the mix lock was left held.
//! Excluded: a NULL allocation, an unarmed fixture and a concurrent change of
//! the mix list.

use core::ffi::{CStr, c_char, c_void};
use core::mem::zeroed;
use std::sync::MutexGuard;

use obs_core::video_mix_init::{
    Host, VIDEO_OUTPUT_INVALIDPARAM, VIDEO_OUTPUT_SUCCESS, create_video_mix,
};

use super::video_reset_repoint_parity::LOCK;

/// `struct vmi_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    /// `video_output_open()`'s answer.
    open: i32,
    /// The three pthread initialization answers: 0 succeeds.
    mutex_init: i32,
    lifecycle_init: i32,
    cond_init: i32,
    /// `obs_init_gpu_conversion()` and `obs_init_textures()`: nonzero succeeds.
    gpu_conversion_ok: u32,
    textures_ok: u32,
    /// The main canvas holds a mix, and the frame rate that mix reports.
    main_mix: u32,
    main_fps_num: u32,
    main_fps_den: u32,
    /// `obs->video.mixes.num`.
    mixes: u32,
    /// The caller's `struct obs_video_info`.
    fps_num: u32,
    fps_den: u32,
    base_width: u32,
    base_height: u32,
    output_width: u32,
    output_height: u32,
    output_format: u32,
    gpu_conversion: u32,
    colorspace: u32,
    range: u32,
    /// The mix before the call: its flags, its video pointer and its own
    /// info, which the call overwrites.
    gpu_was_active: u32,
    raw_was_active: u32,
    was_active: u32,
    tearing_down: u32,
    video_armed: u32,
    mix_gpu_conversion: u32,
    mix_fps_num: u32,
    mix_fps_den: u32,
}

impl Case {
    /// A clean fixture: the output opens, every initialization succeeds, no
    /// mix is listed, the main canvas holds no mix, and the mix has an armed
    /// video and stale flags.
    const OK: Self = Self {
        open: VIDEO_OUTPUT_SUCCESS,
        mutex_init: 0,
        lifecycle_init: 0,
        cond_init: 0,
        gpu_conversion_ok: 1,
        textures_ok: 1,
        main_mix: 0,
        main_fps_num: 30,
        main_fps_den: 1,
        mixes: 0,
        fps_num: 60,
        fps_den: 1,
        base_width: 640,
        base_height: 480,
        output_width: 1920,
        output_height: 1080,
        output_format: 2,
        gpu_conversion: 0,
        colorspace: 2,
        range: 1,
        gpu_was_active: 1,
        raw_was_active: 1,
        was_active: 1,
        tearing_down: 1,
        video_armed: 1,
        mix_gpu_conversion: 1,
        mix_fps_num: 999,
        mix_fps_den: 777,
    };

    fn without(&self, change: impl FnOnce(&mut Self)) -> Self {
        let mut case = *self;
        change(&mut case);
        case
    }
}

/// `struct vmi_state` of the oracle: what the mix looks like after the run.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    ovi_fps_num: u32,
    ovi_fps_den: u32,
    ovi_base_width: u32,
    ovi_output_width: u32,
    ovi_gpu_conversion: u32,
    gpu_conversion: u32,
    gpu_was_active: u32,
    raw_was_active: u32,
    was_active: u32,
    gpu_encoder_tearing_down: u32,
    /// 0 NULL, 1 the armed video, 2 the opened one, 3 anything else.
    video: u32,
    locked: u32,
    main_fps_num: u32,
    main_fps_den: u32,
}

unsafe extern "C" {
    fn oracle_vmi_arm(case: *const Case);
    fn oracle_vmi_free();
    fn oracle_vmi_state(out: *mut State);
    fn oracle_vmi_info() -> *const c_void;
    fn oracle_vmi_mix_ptr() -> *mut c_void;
    fn oracle_vmi_create_c() -> *mut c_void;
    fn oracle_vmi_trace() -> *const c_char;
    fn oracle_vmi_overflowed() -> bool;

    fn oracle_vmi_mark_encoder(mix: *mut c_void);
    fn oracle_vmi_mark_lifecycle(mix: *mut c_void);
    fn oracle_vmi_make_video_info(ovi: *mut c_void);
    fn oracle_vmi_copy_ovi(mix: *mut c_void, ovi: *mut c_void);
    fn oracle_vmi_lock_mixes();
    fn oracle_vmi_mix_count() -> usize;
    fn oracle_vmi_share_main_fps(mix: *mut c_void);
    fn oracle_vmi_unlock_mixes();
    fn oracle_vmi_set_gpu_conversion(mix: *mut c_void, ovi: *mut c_void) -> bool;
    fn oracle_vmi_clear_activity(mix: *mut c_void);
    fn oracle_vmi_set_video_matrix(mix: *mut c_void);
    fn oracle_vmi_open_video_output(mix: *mut c_void) -> i32;
    fn oracle_vmi_init_gpu_encoder_mutex(mix: *mut c_void) -> bool;
    fn oracle_vmi_init_gpu_encoder_lifecycle_mutex(mix: *mut c_void) -> bool;
    fn oracle_vmi_init_gpu_encoder_teardown_cond(mix: *mut c_void) -> bool;
    fn oracle_vmi_clear_tearing_down(mix: *mut c_void);
    fn oracle_vmi_enter_graphics();
    fn oracle_vmi_leave_graphics();
    fn oracle_vmi_init_gpu_conversion(mix: *mut c_void) -> bool;
    fn oracle_vmi_init_textures(mix: *mut c_void) -> bool;
    fn oracle_vmi_free_render_textures(mix: *mut c_void);
    fn oracle_vmi_destroy_gpu_encoder_teardown_cond(mix: *mut c_void);
    fn oracle_vmi_destroy_gpu_encoder_lifecycle_mutex(mix: *mut c_void);
    fn oracle_vmi_destroy_gpu_encoder_mutex(mix: *mut c_void);
    fn oracle_vmi_close_video_output(mix: *mut c_void);
    fn oracle_vmi_log(which: i32);
    fn oracle_vmi_alloc_mix() -> *mut c_void;
    fn oracle_vmi_free_mix(mix: *mut c_void);
}

/// The safe core's host: every step is the oracle export of the same name, so
/// the Rust run drives the original's doubles over the same fixture.
struct Mirror;

impl Host for Mirror {
    type Mix = usize;
    type Ovi = usize;

    fn mark_gpu_encoder_mutex(&mut self, mix: usize) {
        unsafe { oracle_vmi_mark_encoder(mix as *mut c_void) }
    }

    fn mark_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) {
        unsafe { oracle_vmi_mark_lifecycle(mix as *mut c_void) }
    }

    fn make_video_info(&mut self, ovi: usize) {
        unsafe { oracle_vmi_make_video_info(ovi as *mut c_void) }
    }

    fn copy_ovi(&mut self, mix: usize, ovi: usize) {
        unsafe { oracle_vmi_copy_ovi(mix as *mut c_void, ovi as *mut c_void) }
    }

    fn lock_mixes(&mut self) {
        unsafe { oracle_vmi_lock_mixes() }
    }

    fn mix_count(&mut self) -> usize {
        unsafe { oracle_vmi_mix_count() }
    }

    fn share_main_fps(&mut self, mix: usize) {
        unsafe { oracle_vmi_share_main_fps(mix as *mut c_void) }
    }

    fn unlock_mixes(&mut self) {
        unsafe { oracle_vmi_unlock_mixes() }
    }

    fn set_gpu_conversion(&mut self, mix: usize, ovi: usize) -> bool {
        unsafe { oracle_vmi_set_gpu_conversion(mix as *mut c_void, ovi as *mut c_void) }
    }

    fn clear_activity(&mut self, mix: usize) {
        unsafe { oracle_vmi_clear_activity(mix as *mut c_void) }
    }

    fn set_video_matrix(&mut self, mix: usize) {
        unsafe { oracle_vmi_set_video_matrix(mix as *mut c_void) }
    }

    fn open_video_output(&mut self, mix: usize) -> i32 {
        unsafe { oracle_vmi_open_video_output(mix as *mut c_void) }
    }

    fn init_gpu_encoder_mutex(&mut self, mix: usize) -> bool {
        unsafe { oracle_vmi_init_gpu_encoder_mutex(mix as *mut c_void) }
    }

    fn init_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) -> bool {
        unsafe { oracle_vmi_init_gpu_encoder_lifecycle_mutex(mix as *mut c_void) }
    }

    fn init_gpu_encoder_teardown_cond(&mut self, mix: usize) -> bool {
        unsafe { oracle_vmi_init_gpu_encoder_teardown_cond(mix as *mut c_void) }
    }

    fn clear_tearing_down(&mut self, mix: usize) {
        unsafe { oracle_vmi_clear_tearing_down(mix as *mut c_void) }
    }

    fn enter_graphics(&mut self) {
        unsafe { oracle_vmi_enter_graphics() }
    }

    fn leave_graphics(&mut self) {
        unsafe { oracle_vmi_leave_graphics() }
    }

    fn init_gpu_conversion(&mut self, mix: usize) -> bool {
        unsafe { oracle_vmi_init_gpu_conversion(mix as *mut c_void) }
    }

    fn init_textures(&mut self, mix: usize) -> bool {
        unsafe { oracle_vmi_init_textures(mix as *mut c_void) }
    }

    fn free_render_textures(&mut self, mix: usize) {
        unsafe { oracle_vmi_free_render_textures(mix as *mut c_void) }
    }

    fn destroy_gpu_encoder_teardown_cond(&mut self, mix: usize) {
        unsafe { oracle_vmi_destroy_gpu_encoder_teardown_cond(mix as *mut c_void) }
    }

    fn destroy_gpu_encoder_lifecycle_mutex(&mut self, mix: usize) {
        unsafe { oracle_vmi_destroy_gpu_encoder_lifecycle_mutex(mix as *mut c_void) }
    }

    fn destroy_gpu_encoder_mutex(&mut self, mix: usize) {
        unsafe { oracle_vmi_destroy_gpu_encoder_mutex(mix as *mut c_void) }
    }

    fn close_video_output(&mut self, mix: usize) {
        unsafe { oracle_vmi_close_video_output(mix as *mut c_void) }
    }

    fn log_invalid_video_parameters(&mut self) {
        unsafe { oracle_vmi_log(0) }
    }

    fn log_video_output_open_failed(&mut self) {
        unsafe { oracle_vmi_log(1) }
    }

    fn log_gpu_encoder_mutex_failed(&mut self) {
        unsafe { oracle_vmi_log(2) }
    }

    fn log_gpu_encoder_lifecycle_mutex_failed(&mut self) {
        unsafe { oracle_vmi_log(3) }
    }

    fn log_gpu_encoder_teardown_cond_failed(&mut self) {
        unsafe { oracle_vmi_log(4) }
    }

    fn log_gpu_conversion_textures_failed(&mut self) {
        unsafe { oracle_vmi_log(5) }
    }

    fn log_video_mix_textures_failed(&mut self) {
        unsafe { oracle_vmi_log(6) }
    }

    fn alloc_mix(&mut self) -> usize {
        unsafe { oracle_vmi_alloc_mix() as usize }
    }

    fn free_mix(&mut self, mix: usize) {
        unsafe { oracle_vmi_free_mix(mix as *mut c_void) }
    }
}

/// What one run left behind: whether a mix came back, the whole effect log and
/// the mix's state after the run.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    created: bool,
    trace: String,
    state: State,
}

fn observe(created: bool) -> Run {
    // SAFETY: the fixture is armed on this thread by the caller.
    unsafe {
        assert!(
            !oracle_vmi_overflowed(),
            "the oracle's effect log overflowed"
        );
        let mut state: State = zeroed();
        oracle_vmi_state(&mut state);
        Run {
            created,
            trace: CStr::from_ptr(oracle_vmi_trace())
                .to_string_lossy()
                .into_owned(),
            state,
        }
    }
}

/// The C original over the fixture's caller info.
fn c_run(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vmi_arm(case);
        let mix = oracle_vmi_create_c();
        assert!(mix.is_null() || mix == oracle_vmi_mix_ptr());
        let run = observe(!mix.is_null());
        oracle_vmi_free();
        run
    }
}

/// The Rust safe core over the same caller info, every step through the
/// oracle's exports, and the returned mix must be the fixture's own.
fn rust_run(case: &Case) -> Run {
    // SAFETY: as in `c_run`; the safe core only calls the fixture's steps.
    unsafe {
        oracle_vmi_arm(case);
        let mut mirror = Mirror;
        let created = match create_video_mix(&mut mirror, oracle_vmi_info() as usize) {
            Some(mix) => {
                assert_eq!(mix, oracle_vmi_mix_ptr() as usize, "the fixture's mix");
                true
            }
            None => false,
        };
        let run = observe(created);
        oracle_vmi_free();
        run
    }
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

/// The successes: no mixes, a shared frame rate, conversion on and off, and
/// other formats.
fn success_cases() -> Vec<(&'static str, Case)> {
    vec![
        ("no mixes, no conversion", Case::OK),
        (
            "GPU conversion textures",
            Case::OK.without(|c| c.gpu_conversion = 1),
        ),
        (
            "the main mix's frame rate shared",
            Case::OK.without(|c| {
                c.mixes = 1;
                c.main_mix = 1;
            }),
        ),
        (
            "two mixes with no main mix",
            Case::OK.without(|c| c.mixes = 2),
        ),
        (
            "conversion and a shared frame rate",
            Case::OK.without(|c| {
                c.mixes = 1;
                c.main_mix = 1;
                c.gpu_conversion = 1;
                c.main_fps_num = 24_000;
                c.main_fps_den = 1001;
            }),
        ),
        (
            "another format, color space and size",
            Case::OK.without(|c| {
                c.output_format = 6;
                c.colorspace = 1;
                c.range = 0;
                c.base_width = 1280;
                c.base_height = 720;
                c.output_width = 1280;
                c.output_height = 720;
            }),
        ),
        (
            "no video armed and no stale flags",
            Case::OK.without(|c| {
                c.video_armed = 0;
                c.gpu_was_active = 0;
                c.raw_was_active = 0;
                c.was_active = 0;
                c.tearing_down = 0;
                c.mix_gpu_conversion = 0;
            }),
        ),
    ]
}

/// The failures: the open's two refusals and each initialization in turn.
fn failure_cases() -> Vec<(&'static str, Case)> {
    vec![
        (
            "invalid video parameters",
            Case::OK.without(|c| c.open = VIDEO_OUTPUT_INVALIDPARAM),
        ),
        (
            "another video output refusal",
            Case::OK.without(|c| c.open = -2),
        ),
        (
            "an encoder mutex failure",
            Case::OK.without(|c| c.mutex_init = 22),
        ),
        (
            "a lifecycle mutex failure",
            Case::OK.without(|c| c.lifecycle_init = 16),
        ),
        (
            "a teardown condition failure",
            Case::OK.without(|c| c.cond_init = 22),
        ),
        (
            "a conversion texture failure",
            Case::OK.without(|c| {
                c.gpu_conversion = 1;
                c.gpu_conversion_ok = 0;
            }),
        ),
        (
            "a mix texture failure",
            Case::OK.without(|c| c.textures_ok = 0),
        ),
        (
            "a mix texture failure after conversion",
            Case::OK.without(|c| {
                c.gpu_conversion = 1;
                c.textures_ok = 0;
            }),
        ),
        (
            "an open failure with no armed video",
            Case::OK.without(|c| {
                c.open = VIDEO_OUTPUT_INVALIDPARAM;
                c.video_armed = 0;
            }),
        ),
        (
            "a shared frame rate before a texture failure",
            Case::OK.without(|c| {
                c.mixes = 1;
                c.main_mix = 1;
                c.gpu_conversion = 1;
                c.textures_ok = 0;
            }),
        ),
    ]
}

#[test]
fn every_create_matches_c() {
    let _guard = lock();
    for (name, case) in success_cases() {
        let run = rust_run(&case);
        assert!(run.created, "{name}");
        assert_eq!(run, c_run(&case), "{name}");
    }
    for (name, case) in failure_cases() {
        let run = rust_run(&case);
        assert!(!run.created, "{name}");
        assert_eq!(run, c_run(&case), "{name}");
    }
}

/// A probe that compares two empty logs would pass on any regression, so the
/// baseline success must show every step it claims to cover, in order, and
/// the state it leaves behind.
#[test]
fn the_success_trace_shows_every_step_it_covers() {
    let _guard = lock();
    let run = c_run(&Case::OK);
    assert!(run.created);
    let expected = concat!(
        "mark which=encoder ",
        "mark which=lifecycle ",
        "make_vi ovi=same name=video format=2 fps_num=60 fps_den=1 width=1920 height=1080 ",
        "range=1 colorspace=2 cache=6 ",
        "obs lock which=same obs obs unlock which=same ",
        "set_matrix mix=mix vi=same format=2 ",
        "open handle=mix vi=same ret=0 ",
        "mutex_init which=encoder attr=null ret=0 ",
        "mutex_init which=lifecycle attr=null ret=0 ",
        "cond_init cond=same attr=null ret=0 ",
        "obs enter context=same ",
        "init_textures mix=mix ret=true ",
        "leave",
    );
    let (alloc, rest) = run
        .trace
        .split_once(" ret=mix ")
        .expect("the allocation comes first");
    let size = alloc.strip_prefix("alloc size=").expect("the size tag");
    assert!(size.parse::<usize>().is_ok(), "{alloc}");
    assert_eq!(rest, expected);
    let state = State {
        ovi_fps_num: 60,
        ovi_fps_den: 1,
        ovi_base_width: 640,
        ovi_output_width: 1920,
        ovi_gpu_conversion: 0,
        gpu_conversion: 0,
        gpu_was_active: 0,
        raw_was_active: 0,
        was_active: 0,
        gpu_encoder_tearing_down: 0,
        video: 2,
        locked: 0,
        main_fps_num: 30,
        main_fps_den: 1,
    };
    assert_eq!(run.state, state);
}

/// A failure takes the whole unwind, closes the opened output, clears the
/// mix's video pointer, and frees the mix as the very last step.
#[test]
fn a_failure_unwinds_and_frees_the_mix() {
    let _guard = lock();
    let case = Case::OK.without(|c| {
        c.gpu_conversion = 1;
        c.gpu_conversion_ok = 0;
    });
    let run = c_run(&case);
    assert!(!run.created);
    assert!(run.trace.ends_with(" free mix=mix"), "{}", run.trace);
    for expected in [
        "enter context=same",
        "init_conversion mix=mix ret=false",
        "leave",
        "free_textures mix=mix",
        "blog=100 msg=\"Could not initialize GPU video conversion textures\"",
        "cond_destroy cond=same ret=0",
        "mutex_destroy which=lifecycle ret=0",
        "mutex_destroy which=encoder ret=0",
        "close video=opened",
    ] {
        assert!(run.trace.contains(expected), "{expected} in {}", run.trace);
    }
    assert_eq!((run.state.video, run.state.gpu_conversion), (0, 1));
    assert_eq!(run.state.locked, 0);
}

/// The core is read for the lock, the count and the unlock, once more for the
/// main canvas test when the list is not empty, and once more for the main
/// mix's info; the share copies that frame rate only when a main mix exists.
#[test]
fn the_share_runs_only_with_a_main_mix() {
    // Counted by token, not by substring: consecutive reads share one space
    // (" obs obs "), so `matches(" obs ")` would miss the second one.
    fn core_reads(trace: &str) -> usize {
        trace.split(' ').filter(|token| *token == "obs").count()
    }
    let _guard = lock();
    let empty = c_run(&Case::OK);
    assert_eq!(core_reads(&empty.trace), 4);
    let listed = c_run(&Case::OK.without(|c| c.mixes = 1));
    assert_eq!(core_reads(&listed.trace), 5);
    assert_eq!(listed.state.ovi_fps_num, 60);
    assert_eq!(listed.state.ovi_fps_den, 1);
    let shared = c_run(&Case::OK.without(|c| {
        c.mixes = 1;
        c.main_mix = 1;
    }));
    assert_eq!(core_reads(&shared.trace), 6);
    assert_eq!(shared.state.ovi_fps_num, 30);
    assert_eq!(shared.state.ovi_fps_den, 1);
    assert_eq!(shared.state.main_fps_num, 30);
}
