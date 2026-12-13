//! Tier 3 for `libobs/obs-video-reset-repoint.c.h` (#6468): the original C
//! and the Rust shims of `obs_core::video_reset_repoint` on one recording
//! core (`oracle/video_reset_repoint.c`).
//!
//! The field adapters are the real ones, included from libobs, so both sides
//! read and write the same `struct obs_core`: the mix list, the canvas hash,
//! the output and encoder lists. The calls that leave the module — canvas
//! references and videos, the encoder references, unbind, rebind and release,
//! the output starting query — are recording doubles the C reaches through
//! macros renaming its libobs calls and the Rust reaches through the `Videos`
//! methods below. Compared: the effect log of both runs (every reference,
//! video lookup, unbind, release, rebind and starting query in order), the
//! freed and unbound arrays, the output videos and encoder bindings each run
//! left, and the canvas and encoder reference counts.
//!
//! Every case runs at every step of the chain the caller in `obs_reset_video`
//! takes, so a shim that stops early or runs ahead of the C is caught before
//! the final state. Three mutants over the same doubles (a canvas reference
//! taken twice, an unbind that answers nothing, an output write skipped) show
//! the probes see each step they cover.
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use std::sync::Mutex;

use obs_core::video_reset_repoint::{
    Videos, collect_mix_videos, outputs_starting, rebind_encoders, release_freed_videos,
    repoint_outputs, unbind_encoders,
};

const SLOTS: usize = 4;
const LOG: usize = 4096;

/// `struct rp_case` of the oracle, mirrored field for field.
#[repr(C)]
#[derive(Clone, Copy)]
struct Case {
    mixes: u32,
    mix_null: u32,
    mix_video: u32,
    canvases: u32,
    canvas_mix: [i32; SLOTS],
    canvas_new: [i32; SLOTS],
    output_video: [i32; SLOTS],
    encoder_mix: [i32; SLOTS],
    encoder_audio: u32,
    encoder_no_ref: u32,
    encoder_unbind_none: u32,
    starting: u32,
}

impl Case {
    /// A case with nothing in it: no mixes, canvases, outputs or encoders.
    const EMPTY: Self = Self {
        mixes: 0,
        mix_null: 0,
        mix_video: 0,
        canvases: 0,
        canvas_mix: [-3; SLOTS],
        canvas_new: [-3; SLOTS],
        output_video: [-3; SLOTS],
        encoder_mix: [-3; SLOTS],
        encoder_audio: 0,
        encoder_no_ref: 0,
        encoder_unbind_none: 0,
        starting: 0,
    };
}

/// `struct rp_result` of the oracle, mirrored field for field.
#[repr(C)]
struct CResult {
    freed_count: u32,
    freed_video: [i32; SLOTS],
    freed_canvas: [i32; SLOTS],
    unbound_count: u32,
    unbound_encoder: [i32; SLOTS],
    unbound_canvas: [i32; SLOTS],
    starting: bool,
    trace: [c_char; LOG],
}

impl CResult {
    const EMPTY: Self = Self {
        freed_count: 0,
        freed_video: [-3; SLOTS],
        freed_canvas: [-3; SLOTS],
        unbound_count: 0,
        unbound_encoder: [-3; SLOTS],
        unbound_canvas: [-3; SLOTS],
        starting: false,
        trace: [0; LOG],
    };
}

unsafe extern "C" {
    fn oracle_rp_arm(case: *const Case);
    fn oracle_rp_reset_canvases();
    fn oracle_rp_run(case: *const Case, step: c_int, mutant: c_int, out: *mut CResult);
    fn oracle_rp_trace() -> *const c_char;
    fn oracle_rp_log_freed(
        videos: *const *const c_void,
        canvases: *const *const c_void,
        num: usize,
    );
    fn oracle_rp_log_unbound(
        encoders: *const *const c_void,
        canvases: *const *const c_void,
        num: usize,
    );
    fn oracle_rp_log_state();
    fn oracle_rp_log_starting(starting: bool);
    fn oracle_rp_index_of_video(video: *const c_void) -> i32;
    fn oracle_rp_index_of_canvas(canvas: *const c_void) -> i32;
    fn oracle_rp_index_of_encoder(encoder: *const c_void) -> i32;

    fn oracle_rp_canvas_get_ref(canvas: *mut c_void) -> *mut c_void;
    fn oracle_rp_canvas_get_video(canvas: *const c_void) -> *mut c_void;
    fn oracle_rp_canvas_release(canvas: *mut c_void);
    fn oracle_rp_encoder_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn oracle_rp_encoder_unbind_video(
        encoder: *mut c_void,
        videos: *const *mut c_void,
        num: usize,
    ) -> *mut c_void;
    fn oracle_rp_encoder_release(encoder: *mut c_void);
    fn oracle_rp_encoder_rebind_video(encoder: *mut c_void, video: *mut c_void);
    fn oracle_rp_output_starting(output: *const c_void) -> bool;

    fn obs_video_reset_repoint_mixes_lock();
    fn obs_video_reset_repoint_mixes_unlock();
    fn obs_video_reset_repoint_canvases_lock();
    fn obs_video_reset_repoint_canvases_unlock();
    fn obs_video_reset_repoint_outputs_lock();
    fn obs_video_reset_repoint_outputs_unlock();
    fn obs_video_reset_repoint_encoders_lock();
    fn obs_video_reset_repoint_encoders_unlock();
    fn oracle_rp_mix_count() -> usize;
    fn oracle_rp_mix_video(index: usize) -> *mut c_void;
    fn oracle_rp_canvas_first() -> *mut c_void;
    fn oracle_rp_canvas_next(canvas: *mut c_void) -> *mut c_void;
    fn oracle_rp_canvas_mix_video(canvas: *mut c_void) -> *mut c_void;
    fn oracle_rp_output_first() -> *mut c_void;
    fn oracle_rp_output_next(output: *mut c_void) -> *mut c_void;
    fn oracle_rp_output_video(output: *mut c_void) -> *mut c_void;
    fn oracle_rp_output_set_video(output: *mut c_void, video: *mut c_void);
    fn oracle_rp_encoder_first() -> *mut c_void;
    fn oracle_rp_encoder_next(encoder: *mut c_void) -> *mut c_void;
    fn oracle_rp_encoder_is_video(encoder: *mut c_void) -> bool;
}

/// The fixture is one process-wide `obs`, so the probes of this module and of
/// `video_reset_parity` take turns.
pub(crate) static LOCK: Mutex<()> = Mutex::new(());

fn some(handle: *mut c_void) -> Option<*mut c_void> {
    (!handle.is_null()).then_some(handle)
}

fn index_of_video(video: Option<*mut c_void>) -> i32 {
    // SAFETY: a handle the fixture logged; the oracle maps it back by address.
    unsafe { oracle_rp_index_of_video(video.map_or(ptr::null(), |h| h.cast_const())) }
}

fn index_of_canvas(canvas: Option<*mut c_void>) -> i32 {
    // SAFETY: as in `index_of_video`.
    unsafe { oracle_rp_index_of_canvas(canvas.map_or(ptr::null(), |h| h.cast_const())) }
}

fn index_of_encoder(encoder: Option<*mut c_void>) -> i32 {
    // SAFETY: as in `index_of_video`.
    unsafe { oracle_rp_index_of_encoder(encoder.map_or(ptr::null(), |h| h.cast_const())) }
}

/// The C core's fields, reached through the oracle adapters, with every call
/// that leaves the module proxied to the same double the C original reaches.
struct Recorder;

impl Videos for Recorder {
    type Handle = *mut c_void;

    fn mixes_lock(&mut self) {
        // SAFETY: the fixture is armed and owned by this thread.
        unsafe { obs_video_reset_repoint_mixes_lock() }
    }

    fn mixes_unlock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_mixes_unlock() }
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_mix_count() }
    }

    fn mix_video(&mut self, index: usize) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_mix_video(index) })
    }

    fn canvases_lock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_canvases_lock() }
    }

    fn canvases_unlock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_canvases_unlock() }
    }

    fn canvas_first(&mut self) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_canvas_first() })
    }

    fn canvas_next(&mut self, canvas: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_canvas_next(canvas) })
    }

    fn canvas_mix_video(&mut self, canvas: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_canvas_mix_video(canvas) })
    }

    fn canvas_ref(&mut self, canvas: Self::Handle) -> Self::Handle {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_canvas_get_ref(canvas) }
    }

    fn canvas_video(&mut self, canvas: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_canvas_get_video(canvas.cast_const()) })
    }

    fn canvas_release(&mut self, canvas: Option<Self::Handle>) {
        // SAFETY: as in `mixes_lock`; NULL is what the C passes for a mix no
        // canvas owned.
        unsafe { oracle_rp_canvas_release(canvas.unwrap_or(ptr::null_mut())) }
    }

    fn outputs_lock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_outputs_lock() }
    }

    fn outputs_unlock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_outputs_unlock() }
    }

    fn output_first(&mut self) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_output_first() })
    }

    fn output_next(&mut self, output: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_output_next(output) })
    }

    fn output_video(&mut self, output: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_output_video(output) })
    }

    fn set_output_video(&mut self, output: Self::Handle, video: Option<Self::Handle>) {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_output_set_video(output, video.unwrap_or(ptr::null_mut())) }
    }

    fn output_starting(&mut self, output: Self::Handle) -> bool {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_output_starting(output.cast_const()) }
    }

    fn encoders_lock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_encoders_lock() }
    }

    fn encoders_unlock(&mut self) {
        // SAFETY: as in `mixes_lock`.
        unsafe { obs_video_reset_repoint_encoders_unlock() }
    }

    fn encoder_first(&mut self) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_encoder_first() })
    }

    fn encoder_next(&mut self, encoder: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_encoder_next(encoder) })
    }

    fn encoder_is_video(&mut self, encoder: Self::Handle) -> bool {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_encoder_is_video(encoder) }
    }

    fn encoder_ref(&mut self, encoder: Self::Handle) -> Option<Self::Handle> {
        // SAFETY: as in `mixes_lock`.
        some(unsafe { oracle_rp_encoder_get_ref(encoder) })
    }

    fn encoder_unbind(
        &mut self,
        encoder: Self::Handle,
        videos: &[Self::Handle],
    ) -> Option<Self::Handle> {
        if videos.is_empty() {
            return None;
        }
        // SAFETY: as in `mixes_lock`; the array lives for the call.
        some(unsafe { oracle_rp_encoder_unbind_video(encoder, videos.as_ptr(), videos.len()) })
    }

    fn encoder_release(&mut self, encoder: Self::Handle) {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_encoder_release(encoder) }
    }

    fn encoder_rebind(&mut self, encoder: Self::Handle, video: Option<Self::Handle>) {
        // SAFETY: as in `mixes_lock`.
        unsafe { oracle_rp_encoder_rebind_video(encoder, video.unwrap_or(ptr::null_mut())) }
    }
}

/// What one run produced, in the same shape from either side.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    freed_video: Vec<i32>,
    freed_canvas: Vec<i32>,
    unbound_encoder: Vec<i32>,
    unbound_canvas: Vec<i32>,
    starting: bool,
    trace: String,
}

/// Runs the Rust shims up to `step` on the armed fixture, the chain the
/// caller in `obs_reset_video` takes.
fn shim_run(case: &Case, step: i32) -> Run {
    // SAFETY: the fixture is this thread's; every call below is the shim's
    // own sequence through the oracle adapters and doubles.
    unsafe {
        oracle_rp_arm(case);
    }
    let mut core = Recorder;

    let freed = collect_mix_videos(&mut core);
    let freed_video: Vec<i32> = freed
        .iter()
        .map(|entry| index_of_video(Some(entry.video)))
        .collect();
    let freed_canvas: Vec<i32> = freed
        .iter()
        .map(|entry| index_of_canvas(entry.canvas))
        .collect();
    let videos: Vec<*const c_void> = freed.iter().map(|entry| entry.video.cast_const()).collect();
    let canvases: Vec<*const c_void> = freed
        .iter()
        .map(|entry| entry.canvas.map_or(ptr::null(), |h| h.cast_const()))
        .collect();
    // SAFETY: the arrays hold handles the fixture owns for this run.
    unsafe { oracle_rp_log_freed(videos.as_ptr(), canvases.as_ptr(), freed.len()) };
    // The reset itself, between collecting and repointing: every canvas gets
    // its new mix. Only the caller in `obs_reset_video` does this, so both
    // runs call it at the same point.
    unsafe { oracle_rp_reset_canvases() };
    if step >= 1 {
        repoint_outputs(&mut core, &freed);
    }

    let mut unbound_encoder = Vec::new();
    let mut unbound_canvas = Vec::new();
    let mut unbound = Vec::new();
    if step >= 2 {
        unbound = unbind_encoders(&mut core, &freed);
        unbound_encoder = unbound
            .iter()
            .map(|entry| index_of_encoder(Some(entry.encoder)))
            .collect();
        unbound_canvas = unbound
            .iter()
            .map(|entry| index_of_canvas(entry.canvas))
            .collect();
        let encoders: Vec<*const c_void> = unbound
            .iter()
            .map(|entry| entry.encoder.cast_const())
            .collect();
        let canvases: Vec<*const c_void> = unbound
            .iter()
            .map(|entry| entry.canvas.map_or(ptr::null(), |h| h.cast_const()))
            .collect();
        // SAFETY: as in `oracle_rp_log_freed`.
        unsafe { oracle_rp_log_unbound(encoders.as_ptr(), canvases.as_ptr(), unbound.len()) };
    }

    if step >= 3 {
        rebind_encoders(&mut core, &unbound);
    }

    let mut starting = false;
    if step >= 4 {
        starting = outputs_starting(&mut core);
        // SAFETY: the fixture is still armed.
        unsafe { oracle_rp_log_starting(starting) };
    }

    if step >= 5 {
        release_freed_videos(&mut core, &freed);
    }

    // SAFETY: the fixture is still armed and the log belongs to it.
    let trace = unsafe {
        oracle_rp_log_state();
        CStr::from_ptr(oracle_rp_trace())
            .to_string_lossy()
            .into_owned()
    };

    Run {
        freed_video,
        freed_canvas,
        unbound_encoder,
        unbound_canvas,
        starting,
        trace,
    }
}

/// Runs the original C up to `step` on the armed fixture; `mutant` breaks one
/// double first.
fn c_run(case: &Case, step: i32, mutant: i32) -> Run {
    let mut out = CResult::EMPTY;
    // SAFETY: the case is a C-layout value and `out` a C-layout result the
    // oracle fills; the fixture is this thread's.
    unsafe { oracle_rp_run(case, step as c_int, mutant as c_int, &mut out) };
    let freed = out.freed_count as usize;
    let unbound = out.unbound_count as usize;
    let trace = unsafe {
        CStr::from_ptr(out.trace.as_ptr())
            .to_string_lossy()
            .into_owned()
    };
    Run {
        freed_video: out.freed_video[..freed].to_vec(),
        freed_canvas: out.freed_canvas[..freed].to_vec(),
        unbound_encoder: out.unbound_encoder[..unbound].to_vec(),
        unbound_canvas: out.unbound_canvas[..unbound].to_vec(),
        starting: out.starting,
        trace,
    }
}

/// The cases the probes run: what the fixture holds before the reset.
fn cases() -> Vec<(&'static str, Case)> {
    vec![
        (
            "two mixes owned by two canvases",
            Case {
                mixes: 2,
                mix_video: 0b11,
                canvases: 2,
                canvas_mix: [0, 1, -3, -3],
                canvas_new: [0, 1, -3, -3],
                output_video: [0, 1, -3, -3],
                encoder_mix: [0, 1, -3, -3],
                starting: 0b01,
                ..Case::EMPTY
            },
        ),
        (
            "canvases without a mix: outputs and encoders go to nothing",
            Case {
                mixes: 2,
                mix_video: 0b11,
                canvases: 2,
                canvas_mix: [-1, -1, -3, -3],
                canvas_new: [-1, -1, -3, -3],
                output_video: [0, 1, -3, -3],
                encoder_mix: [0, 1, -3, -3],
                ..Case::EMPTY
            },
        ),
        (
            "a NULL mix and a mix without video are skipped",
            Case {
                mixes: 3,
                mix_null: 0b010,
                mix_video: 0b101,
                canvases: 2,
                canvas_mix: [0, 2, -3, -3],
                canvas_new: [0, 2, -3, -3],
                output_video: [0, 2, -3, -3],
                encoder_mix: [0, 2, -3, -3],
                ..Case::EMPTY
            },
        ),
        (
            "audio encoders, encoders without a reference, encoders unbound to nothing",
            Case {
                mixes: 2,
                mix_video: 0b11,
                canvases: 2,
                canvas_mix: [0, 1, -3, -3],
                canvas_new: [0, 1, -3, -3],
                output_video: [0, 1, -3, -3],
                encoder_mix: [0, 1, 1, -3],
                encoder_audio: 0b0001,
                encoder_no_ref: 0b0010,
                encoder_unbind_none: 0b0100,
                ..Case::EMPTY
            },
        ),
        (
            "an output holding a video the reset never collected",
            Case {
                mixes: 1,
                mix_video: 0b1,
                canvases: 1,
                canvas_mix: [0, -3, -3, -3],
                canvas_new: [0, -3, -3, -3],
                output_video: [-2, 0, -3, -3],
                encoder_mix: [0, -3, -3, -3],
                starting: 0b10,
                ..Case::EMPTY
            },
        ),
        (
            "no mixes, no canvas mix: the freed list is empty",
            Case {
                mixes: 0,
                canvases: 1,
                canvas_mix: [-1, -3, -3, -3],
                canvas_new: [-1, -3, -3, -3],
                output_video: [-1, -3, -3, -3],
                encoder_mix: [-1, -3, -3, -3],
                ..Case::EMPTY
            },
        ),
        (
            "four of everything, last output starting",
            Case {
                mixes: 4,
                mix_video: 0b1111,
                canvases: 4,
                canvas_mix: [0, 1, 2, 3],
                canvas_new: [0, 1, 2, 3],
                output_video: [0, 1, 2, 3],
                encoder_mix: [0, 1, 2, 3],
                starting: 0b1000,
                ..Case::EMPTY
            },
        ),
    ]
}

#[test]
fn every_step_matches_c() {
    let _guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    for (name, case) in cases() {
        for step in 0..=5 {
            let c = c_run(&case, step, 0);
            let shim = shim_run(&case, step);
            assert_eq!(c, shim, "{name}, step {step}");
        }
    }
}

#[test]
fn mutants_are_seen() {
    let _guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let case = &cases()[0].1;
    // Each mutant breaks the step that runs from `first` on: the canvas
    // reference is taken while collecting, the unbind happens at step 2, the
    // output write at step 1.
    for (mutant, first) in [(1, 0), (2, 2), (3, 1)] {
        for step in first..=5 {
            let shim = shim_run(case, step);
            assert_ne!(
                c_run(case, step, mutant),
                shim,
                "mutant {mutant} at step {step} changed nothing the probe looks at"
            );
        }
    }
}
