//! Tier 3 for `libobs/obs-video-free.c.h` (#6478): the original C and the
//! Rust shims of `obs_core::video_free` on one fixture (`oracle/video_free.c`).
//!
//! The field adapters are the real ones, included from libobs, so both sides
//! reach the same `struct obs_core` and the same `struct obs_core_video_mix`:
//! the video gate, the mix's own close, the render-textures step, the two
//! buffer deques and the reset flags, the encoder state, the list's lock and
//! walk, the remaining-views warning, the ready encoder groups, the task deque
//! and the device's context and handles. Every call that leaves the module is
//! a recording double both sides reach under the original's name, so the log
//! of effects compares exactly, and every field the teardown writes (`bfree`
//! is recorded, not taken) is compared after it.
//!
//! The mix list never holds NULL: the original dereferenced each entry, while
//! the Rust module skips a NULL slot, a difference recorded on #6478. Four
//! mutants of the C side (a walk that leaves the last mix, a warning without a
//! surviving view, effects destroyed outside the context, a device torn down
//! with none) show the probes see the steps they cover.
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::zeroed;
use std::sync::MutexGuard;

use super::video_reset_repoint_parity::LOCK;

/// Mixes the fixture can arm.
const SLOTS: usize = 4;

/// `struct vf_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    /// Entries in the mix list.
    mixes: u32,
    /// Bit i: mix i opened a video.
    has_video_mask: u32,
    /// Bit i: mix i has a view.
    has_view_mask: u32,
    /// A graphics device is present, with every handle it owns.
    graphics: u32,
    /// Ready encoder groups to release.
    ready_groups: u32,
}

impl Case {
    /// An empty core: no mix, no ready group, no device.
    const fn bare() -> Self {
        Self {
            mixes: 0,
            has_video_mask: 0,
            has_view_mask: 0,
            graphics: 0,
            ready_groups: 0,
        }
    }

    fn with(self, change: impl FnOnce(&mut Self)) -> Self {
        let mut case = self;
        change(&mut case);
        case
    }
}

/// `struct vf_mix_state` of the oracle: what one mix looks like after the run.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MixState {
    present: i32,
    video_is_null: i32,
    texture_rendered: i32,
    textures_copied: i32,
    texture_converted: i32,
    cur_texture: i32,
    gpu_encoder_active: i32,
    gpu_encoders: u32,
    buffers_freed: i32,
    buffers_gpu_freed: i32,
}

/// `struct vf_core_state` of the oracle: what the core looks like after it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CoreState {
    mixes_num: u32,
    mixes_array_is_null: i32,
    ready_groups_num: u32,
    ready_groups_array_is_null: i32,
    tasks_is_null: i32,
    graphics_is_null: i32,
}

unsafe extern "C" {
    fn oracle_vf_arm(case: *const Case);
    fn oracle_vf_free();
    fn oracle_vf_free_mix_c(slot: c_int);
    fn oracle_vf_free_video_c();
    fn oracle_vf_free_graphics_c();
    fn oracle_vf_mutant(which: c_int);
    fn oracle_vf_mix_ptr(slot: c_int) -> *mut c_void;
    fn oracle_vf_mix_state(slot: c_int, out: *mut MixState);
    fn oracle_vf_core_state(out: *mut CoreState);
    fn oracle_vf_trace() -> *const c_char;
    fn oracle_vf_overflowed() -> bool;

    fn obs_free_video_mix(video: *mut c_void);
    fn obs_free_video();
    fn obs_free_graphics();
}

/// What one run left behind: the whole effect log, every mix and the core.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    trace: String,
    mixes: Vec<MixState>,
    core: CoreState,
}

fn observe() -> Run {
    // SAFETY: the fixture is armed on this thread by the caller.
    unsafe {
        assert!(
            !oracle_vf_overflowed(),
            "the oracle's effect log overflowed"
        );
        let mut mixes = Vec::with_capacity(SLOTS);
        for slot in 0..SLOTS {
            let mut state: MixState = zeroed();
            oracle_vf_mix_state(slot as c_int, &mut state);
            mixes.push(state);
        }
        let mut core: CoreState = zeroed();
        oracle_vf_core_state(&mut core);
        Run {
            trace: CStr::from_ptr(oracle_vf_trace())
                .to_string_lossy()
                .into_owned(),
            mixes,
            core,
        }
    }
}

/// The C original over one mix.
fn c_mix(case: &Case, slot: i32) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vf_arm(case);
        oracle_vf_free_mix_c(slot);
        observe()
    }
}

/// The Rust shim over the same mix, which the oracle keeps alive.
fn shim_mix(case: &Case, slot: i32) -> Run {
    // SAFETY: as in `c_mix`; the shim frees the mix the fixture armed.
    unsafe {
        oracle_vf_arm(case);
        obs_free_video_mix(oracle_vf_mix_ptr(slot));
        observe()
    }
}

/// The C original over the whole core: the list, then the device.
fn c_whole(case: &Case) -> Run {
    // SAFETY: the case is `#[repr(C)]` and the fixture is this thread's.
    unsafe {
        oracle_vf_arm(case);
        oracle_vf_free_video_c();
        oracle_vf_free_graphics_c();
        observe()
    }
}

/// The Rust shims over the same core, in the order `obs_free_data()` takes.
fn shim_whole(case: &Case) -> Run {
    // SAFETY: as in `c_whole`; the shims free the fixture's own lists.
    unsafe {
        oracle_vf_arm(case);
        obs_free_video();
        obs_free_graphics();
        observe()
    }
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

/// A mix with and without a video, and the device it may or may not have.
fn mix_cases() -> Vec<(&'static str, Case)> {
    vec![
        ("a mix without a video", Case::bare().with(|c| c.mixes = 1)),
        (
            "a mix with a video and no device",
            Case::bare().with(|c| {
                c.mixes = 1;
                c.has_video_mask = 0b1;
            }),
        ),
        (
            "a mix with a video and a device",
            Case::bare().with(|c| {
                c.mixes = 1;
                c.has_video_mask = 0b1;
                c.graphics = 1;
            }),
        ),
        (
            "a mix whose video is the second of two",
            Case::bare().with(|c| {
                c.mixes = 2;
                c.has_video_mask = 0b10;
            }),
        ),
    ]
}

/// The list's shapes: empty, one, many, and one that outlived its view.
fn list_cases() -> Vec<(&'static str, Case)> {
    vec![
        ("an empty list", Case::bare()),
        ("one mix", Case::bare().with(|c| c.mixes = 1)),
        (
            "three mixes",
            Case::bare().with(|c| {
                c.mixes = 3;
                c.has_video_mask = 0b101;
            }),
        ),
        (
            "two mixes that outlived their views",
            Case::bare().with(|c| {
                c.mixes = 2;
                c.has_view_mask = 0b11;
            }),
        ),
        (
            "one surviving view of three",
            Case::bare().with(|c| {
                c.mixes = 3;
                c.has_view_mask = 0b010;
            }),
        ),
        (
            "two ready groups and a task",
            Case::bare().with(|c| c.ready_groups = 2),
        ),
    ]
}

#[test]
fn every_mix_free_matches_c() {
    let _guard = lock();
    for (name, case) in mix_cases() {
        // Only the slots this case armed: a slot past its list is no mix,
        // and neither side is given one.
        for slot in 0..(case.mixes.min(SLOTS as u32) as i32) {
            let c = c_mix(&case, slot);
            assert_eq!(c, shim_mix(&case, slot), "{name}, slot {slot}");
        }
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vf_free() };
}

#[test]
fn every_list_matches_c() {
    let _guard = lock();
    for (name, case) in list_cases() {
        let c = c_whole(&case);
        assert_eq!(c.core.tasks_is_null, 0, "{name}: a reset keeps the tasks");
        assert_eq!(c, shim_whole(&case), "{name}");
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vf_free() };
}

#[test]
fn every_device_matches_c() {
    let _guard = lock();
    for (name, case) in [
        ("no device", Case::bare()),
        (
            "a device with no mix",
            Case::bare().with(|c| c.graphics = 1),
        ),
        (
            "a device with a mix and a ready group",
            Case::bare().with(|c| {
                c.mixes = 1;
                c.has_video_mask = 1;
                c.graphics = 1;
                c.ready_groups = 1;
            }),
        ),
    ] {
        let c = c_whole(&case);
        assert_eq!(c, shim_whole(&case), "{name}");
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vf_free() };
}

/// A probe that compares two empty logs would pass on any regression, so the
/// full teardown must show every step it claims to cover, and the fields the
/// teardown writes must be the reset ones.
#[test]
fn the_full_log_shows_every_step_it_covers() {
    let _guard = lock();
    let case = Case::bare().with(|c| {
        c.mixes = 2;
        c.has_video_mask = 0b11;
        c.has_view_mask = 0b01;
        c.graphics = 1;
        c.ready_groups = 2;
    });
    let run = c_whole(&case);
    for expected in [
        "lock",
        "close = ?",
        "textures = 0",
        "gate_destroy = 0",
        "free = 0",
        "close = ?",
        "textures = 1",
        "gate_destroy = 1",
        "free = 1",
        "blog 200 \" Number of remaining views: %ld \" = 1",
        "unlock",
        "release = group",
        "enter context = device",
        "texture = transparent",
        "sampler = sampler",
        "effect = default",
        "effect = bilinear-lowres",
        "leave",
        "destroy = device",
    ] {
        assert!(run.trace.contains(expected), "{expected} in {}", run.trace);
    }
    assert_eq!(run.core.mixes_num, 0);
    assert_eq!(run.core.mixes_array_is_null, 1);
    assert_eq!(run.core.graphics_is_null, 1);
    for mix in &run.mixes[..2] {
        assert_eq!(
            *mix,
            MixState {
                present: 1,
                video_is_null: 1,
                texture_rendered: 0,
                textures_copied: 0,
                texture_converted: 0,
                cur_texture: 0,
                gpu_encoder_active: 0,
                gpu_encoders: 0,
                buffers_freed: 1,
                buffers_gpu_freed: 1,
            }
        );
    }
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vf_free() };
}

/// A mix without a video keeps everything its video branch would have reset,
/// as the original's single gate does.
#[test]
fn a_mix_without_a_video_keeps_its_state() {
    let _guard = lock();
    let case = Case::bare().with(|c| c.mixes = 1);
    let run = c_mix(&case, 0);
    assert!(!run.trace.contains("close"), "{}", run.trace);
    assert_eq!(
        run.mixes[0],
        MixState {
            present: 1,
            video_is_null: 1,
            texture_rendered: 1,
            textures_copied: 2,
            texture_converted: 1,
            cur_texture: 3,
            gpu_encoder_active: 2,
            gpu_encoders: 1,
            buffers_freed: 0,
            buffers_gpu_freed: 0,
        }
    );
    // SAFETY: the fixture is this thread's and the run is over.
    unsafe { oracle_vf_free() };
}

/// The warning is gated on a surviving view, so a list that outlived none of
/// them logs nothing.
#[test]
fn the_warning_needs_a_surviving_view() {
    let _guard = lock();
    let with_view = c_whole(&Case::bare().with(|c| {
        c.mixes = 1;
        c.has_view_mask = 1;
    }));
    assert!(with_view.trace.contains("blog"), "{}", with_view.trace);
    let without = c_whole(&Case::bare().with(|c| c.mixes = 2));
    assert!(!without.trace.contains("blog"), "{}", without.trace);
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vf_free() };
}

/// Each mutant breaks one compared item and must be seen: the short walk is
/// the log and the fields, the ungated warning is the log, the effects outside
/// the context are the order, and the device torn down with none is the log.
#[test]
fn mutants_are_seen() {
    let _guard = lock();
    let mutants = [
        (
            1,
            Case::bare().with(|c| {
                c.mixes = 2;
                c.has_video_mask = 0b11;
            }),
        ),
        (2, Case::bare().with(|c| c.mixes = 1)),
        (
            3,
            Case::bare().with(|c| {
                c.mixes = 1;
                c.has_video_mask = 1;
                c.graphics = 1;
            }),
        ),
        (4, Case::bare()),
    ];
    for (which, case) in mutants {
        let real = c_whole(&case);
        // SAFETY: the fixture is this thread's; the mutant takes the same
        // steps as the original with one of them wrong.
        let mutant = unsafe {
            oracle_vf_arm(&case);
            oracle_vf_mutant(which);
            observe()
        };
        assert_ne!(mutant, real, "mutant {which} not seen");
    }
    // SAFETY: the fixture is this thread's and the runs are over.
    unsafe { oracle_vf_free() }
}
