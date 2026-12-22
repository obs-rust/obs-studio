//! C ABI for `libobs/obs-video-idle-skip.c.h`, the idle full-canvas GPU
//! render-skip predicate of `output_frame()` in `obs-video.c`, declared in
//! `libobs/obs-video-idle-skip.h` without `EXPORT`.
//!
//! The input struct crosses as a `#[repr(C)]` mirror whose layout Tier 2
//! checks against the C. A NULL input is answered `false` here, as the inline
//! C predicate did. The shim stays hidden (`rust-hidden.d`).

use crate::video_idle_skip::{self as idle_skip, IdleSkipInput};

/// `struct obs_video_idle_skip_input` (`obs-video-idle-skip.h`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(non_camel_case_types)]
pub struct obs_video_idle_skip_input {
    pub raw_active: bool,
    pub gpu_active: bool,
    pub display_managed: bool,
    pub enabled_displays: usize,
    pub draw_callbacks: usize,
    pub rendered_callbacks: usize,
    pub pending_frames: usize,
    pub encoder_only_mix: bool,
    pub canvas_mix: bool,
    pub texture_requested: bool,
}

impl From<obs_video_idle_skip_input> for IdleSkipInput {
    fn from(i: obs_video_idle_skip_input) -> Self {
        Self {
            raw_active: i.raw_active,
            gpu_active: i.gpu_active,
            display_managed: i.display_managed,
            enabled_displays: i.enabled_displays,
            draw_callbacks: i.draw_callbacks,
            rendered_callbacks: i.rendered_callbacks,
            pending_frames: i.pending_frames,
            encoder_only_mix: i.encoder_only_mix,
            canvas_mix: i.canvas_mix,
            texture_requested: i.texture_requested,
        }
    }
}

/// `bool obs_video_can_skip_idle_render(const struct obs_video_idle_skip_input *in)`.
///
/// # Safety
///
/// `input` is NULL or points to a readable `obs_video_idle_skip_input` for the
/// duration of the call. The struct is copied before it is read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_can_skip_idle_render(
    input: *const obs_video_idle_skip_input,
) -> bool {
    if input.is_null() {
        return false;
    }
    // SAFETY: non-NULL and readable by the caller contract; copied, not
    // borrowed, so no reference outlives the call.
    let input = unsafe { input.read() };
    idle_skip::can_skip_idle_render(&input.into())
}
