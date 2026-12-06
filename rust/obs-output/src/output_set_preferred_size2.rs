//! `obs_output_set_preferred_size2()`
//! (`libobs/obs-output-set-preferred-size2.c.h`, #6218).
//!
//! It refuses, in this order: a NULL output (the `obs_output_valid()`
//! diagnostic), an output without the video flag (the `log_flag_video`
//! warning, which logs as it tests), an index outside the video slots
//! (silently) and an active output (a warning naming the output). Otherwise
//! the default slot's size becomes the raw output's scaled size, and an
//! encoded output passes the size to the slot's video encoder, if the slot
//! holds one.
//!
//! The slot decisions are [`crate::output_slots`]'. Every read and write of
//! the output and the encoder goes through [`Output`], in the original's
//! order, so the private layout stays in C.
use crate::output_slots::{SlotKind, default_index, slot_exists};
use core::ffi::CStr;

/// `obs_output_set_preferred_size2`: the name its checks log.
pub const SET_PREFERRED_SIZE2: &CStr = c"obs_output_set_preferred_size2";

/// One output, as `obs_output_set_preferred_size2()` sees it.
pub trait Output {
    /// A video encoder (`obs_encoder_t *`), never NULL.
    type Encoder: Copy;

    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `log_flag_video(output, func)`: the output has the video flag, else a
    /// warning.
    fn flag_video(&mut self, func: &'static CStr) -> bool;
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// The warning that the resolution can't change while the output is
    /// active.
    fn warn_active(&mut self);
    /// `output->scaled_width = width; output->scaled_height = height`.
    fn store_scaled(&mut self, width: u32, height: u32);
    /// `flag_encoded(output)`, without a log.
    fn flag_encoded(&mut self) -> bool;
    /// `output->video_encoders[idx]`, for a video slot index.
    fn slot(&mut self, idx: usize) -> Option<Self::Encoder>;
    /// `obs_encoder_set_scaled_size(encoder, width, height)`.
    fn set_scaled_size(&mut self, encoder: Self::Encoder, width: u32, height: u32);
}

/// `obs_output_set_preferred_size2(output, width, height, idx)`.
pub fn set_preferred_size2<O: Output>(output: &mut O, width: u32, height: u32, idx: usize) {
    if !output.valid(SET_PREFERRED_SIZE2) || !output.flag_video(SET_PREFERRED_SIZE2) {
        return;
    }
    if !slot_exists(SlotKind::Video, idx) {
        return;
    }
    if output.active() {
        output.warn_active();
        return;
    }

    // Used for raw video output.
    if default_index(idx) {
        output.store_scaled(width, height);
    }

    if output.flag_encoded()
        && let Some(encoder) = output.slot(idx)
    {
        output.set_scaled_size(encoder, width, height);
    }
}
