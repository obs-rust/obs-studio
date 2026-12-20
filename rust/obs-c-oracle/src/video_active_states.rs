//! The oracle's fixture and steps for `libobs/obs-video-active-states.c.h`
//! (#7182): the original (and its real field adapters) and the Rust safe core
//! of `obs_core::video_active_states` on one fixture
//! (`oracle/video_active_states.c`).
use core::ffi::{c_char, c_long, c_void};

unsafe extern "C" {
    /// Arms the thread's fixture from `case` (a `struct vats_case`), keeping a
    /// previous one and starting a fresh trace.
    pub fn oracle_vats_arm(case: *const c_void);
    /// Frees the thread's fixture.
    pub fn oracle_vats_free();
    /// Reads the state captured by the last run (a `struct vats_state`).
    pub fn oracle_vats_state(out: *mut c_void);
    /// The trace so far.
    pub fn oracle_vats_trace() -> *const c_char;
    /// Whether the trace overflowed.
    pub fn oracle_vats_overflowed() -> bool;
    /// Runs the original C and `candidate` on the same fixture; 0 means the
    /// final states, traces and untouched checks all match.
    pub fn oracle_vats_probe(candidate: Option<unsafe extern "C" fn()>, case: *const c_void)
    -> u32;
    /// Runs the original C on `case`, reporting its final state (a
    /// `struct vats_state`) and trace.
    pub fn oracle_vats_original(
        case: *const c_void,
        state: *mut c_void,
        trace: *mut c_char,
        trace_size: usize,
    );

    /// The real field adapters against the fixture.
    pub fn oracle_vats_adapters() -> bool;
    pub fn oracle_vats_lock_mixes();
    pub fn oracle_vats_unlock_mixes();
    pub fn oracle_vats_mix_count() -> usize;
    pub fn oracle_vats_mix_at(index: usize) -> *mut c_void;
    pub fn oracle_vats_raw_was_active(mix: *mut c_void) -> bool;
    pub fn oracle_vats_gpu_was_active(mix: *mut c_void) -> bool;
    pub fn oracle_vats_was_active(mix: *mut c_void) -> bool;
    pub fn oracle_vats_raw_active(mix: *mut c_void) -> c_long;
    pub fn oracle_vats_gpu_encoder_active(mix: *mut c_void) -> c_long;
    pub fn oracle_vats_clear_base_frame_data(mix: *mut c_void);
    pub fn oracle_vats_clear_raw_frame_data(mix: *mut c_void);
    pub fn oracle_vats_clear_gpu_frame_data(mix: *mut c_void);
    pub fn oracle_vats_set_gpu_was_active(mix: *mut c_void, active: bool);
    pub fn oracle_vats_set_raw_was_active(mix: *mut c_void, active: bool);
    pub fn oracle_vats_set_was_active(mix: *mut c_void, active: bool);
}
