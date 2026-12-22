//! `oracle_*` build of `libobs/obs-video-idle-skip.c.h`
//! (oracle/video_idle_skip.c): the idle full-canvas GPU render-skip predicate
//! of `output_frame()`, renamed.
//!
//! The input is an untyped pointer that callers lay out themselves.
//! [`oracle_video_idle_skip_layout`] says how the C sees `struct
//! obs_video_idle_skip_input`.

use core::ffi::c_void;

/// Index of each entry in `oracle_video_idle_skip_layout`, in the C's order.
pub const LAYOUT_NAMES: [&str; 12] = [
    "sizeof(struct obs_video_idle_skip_input)",
    "alignof(struct obs_video_idle_skip_input)",
    "offsetof(struct obs_video_idle_skip_input, raw_active)",
    "offsetof(struct obs_video_idle_skip_input, gpu_active)",
    "offsetof(struct obs_video_idle_skip_input, display_managed)",
    "offsetof(struct obs_video_idle_skip_input, enabled_displays)",
    "offsetof(struct obs_video_idle_skip_input, draw_callbacks)",
    "offsetof(struct obs_video_idle_skip_input, rendered_callbacks)",
    "offsetof(struct obs_video_idle_skip_input, pending_frames)",
    "offsetof(struct obs_video_idle_skip_input, encoder_only_mix)",
    "offsetof(struct obs_video_idle_skip_input, canvas_mix)",
    "offsetof(struct obs_video_idle_skip_input, texture_requested)",
];

unsafe extern "C" {
    /// `input` is NULL or points to a `struct obs_video_idle_skip_input`.
    pub fn oracle_obs_video_can_skip_idle_render(input: *const c_void) -> bool;

    /// The entry named `LAYOUT_NAMES[which]`; `usize::MAX` out of range.
    pub fn oracle_video_idle_skip_layout(which: usize) -> usize;
}
