//! The oracle's fixture and steps for `libobs/obs-video-mix-reuse.c.h`
//! (#7283): the original (`can_reuse_mix_texture()`) and its real field
//! adapters, and the Rust safe core of `obs_core::video_mix_reuse` on one
//! fixture (`oracle/video_mix_reuse.c`).
use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// Runs the original C and `candidate` on the same fixture; 0 means the
    /// answer, index, traces and untouched checks all match.
    pub fn oracle_vmr_probe(candidate: Option<unsafe extern "C" fn()>, case: *const c_void) -> u32;
    /// Runs the original C on `case`, reporting its result and trace.
    pub fn oracle_vmr_original(
        case: *const c_void,
        state: *mut c_void,
        trace: *mut c_char,
        trace_size: usize,
    );
    /// The real field adapters against the fixture.
    pub fn oracle_vmr_adapters() -> bool;
    /// The fixture input mix, mix count and listed entry.
    pub fn oracle_vmr_input() -> *const c_void;
    pub fn oracle_vmr_count() -> usize;
    pub fn oracle_vmr_at(index: usize) -> *const c_void;
    /// The real field adapters for the Mirror host.
    pub fn oracle_vmr_view(mix: *const c_void) -> usize;
    pub fn oracle_vmr_render_space(mix: *const c_void) -> i32;
    pub fn oracle_vmr_base_width(mix: *const c_void) -> u32;
    pub fn oracle_vmr_base_height(mix: *const c_void) -> u32;
    pub fn oracle_vmr_rendered(mix: *const c_void) -> bool;
    /// Stores the candidate's answer and index for the fixture probe.
    pub fn oracle_vmr_record(matched: bool, idx: usize);
}
