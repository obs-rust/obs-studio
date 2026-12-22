//! Safe core of `libobs/obs-video-idle-skip.c.h` (#7288): whether
//! `output_frame()` in `obs-video.c.h` can skip the full-canvas GPU render.
//!
//! [`can_skip_idle_render`] only decides. `render_main_texture()`, the main
//! scene's `gs_begin_scene()`/`gs_end_scene()` and `gs_flush()` stay in the C,
//! which already holds every count and flag in [`IdleSkipInput`].
//!
//! The guards run in the original's order. Any raw video output or GPU encoder
//! active, any main draw or rendered callback registered, or any pending GPU
//! encode frame post forces rendering. An encoder-only mix may otherwise skip
//! even without a display lifecycle. Headless callers (no `obs_display` ever
//! created) always render; an active display lifecycle skips when no display
//! is enabled, and a canvas mix (#7455) also when no draw asked for its
//! texture since its last frame.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What `output_frame()` looks at (`struct obs_video_idle_skip_input`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IdleSkipInput {
    /// A raw video output is active on this mix.
    pub raw_active: bool,
    /// A GPU encoder is active on this mix.
    pub gpu_active: bool,
    /// At least one `obs_display` has been created.
    pub display_managed: bool,
    /// Displays currently enabled.
    pub enabled_displays: usize,
    /// Main draw callbacks registered.
    pub draw_callbacks: usize,
    /// Main rendered callbacks registered.
    pub rendered_callbacks: usize,
    /// Pending GPU-encode frame posts waiting to be flushed or signaled.
    pub pending_frames: usize,
    /// The mix is encoder-only (no canvas or display readers).
    pub encoder_only_mix: bool,
    /// The mix is not the main canvas's: only `obs_render_canvas_texture*()`
    /// and its own outputs read its texture (#7455).
    pub canvas_mix: bool,
    /// `obs_render_canvas_texture*()` asked for this mix's texture since its
    /// last frame. Read only for a canvas mix.
    pub texture_requested: bool,
}

/// `bool obs_video_can_skip_idle_render(const struct obs_video_idle_skip_input *in)`.
///
/// The caller answers `false` for a NULL input before reaching this function
/// (see [`crate::ffi::video_idle_skip::obs_video_can_skip_idle_render`]).
#[must_use]
pub fn can_skip_idle_render(input: &IdleSkipInput) -> bool {
    if input.raw_active || input.gpu_active {
        return false;
    }
    if input.draw_callbacks > 0 || input.rendered_callbacks > 0 {
        return false;
    }
    if input.pending_frames > 0 {
        return false;
    }
    if input.encoder_only_mix {
        return true;
    }
    if !input.display_managed {
        return false;
    }
    if input.enabled_displays == 0 {
        return true;
    }
    input.canvas_mix && !input.texture_requested
}
