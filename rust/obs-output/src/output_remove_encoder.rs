//! `obs_output_remove_encoder()` and `obs_output_remove_encoder_internal()`
//! (`libobs/obs-output-remove-encoder.c.h`, #6259).
//!
//! A NULL output stops at the `obs_output_valid()` diagnostic, each entry
//! with its own name. `obs_output_remove_encoder()` then leaves an active
//! output alone and otherwise runs the internal removal, which checks the
//! output again.
//!
//! The internal removal looks only in the slots the encoder's type can be in
//! ([`type_ok`], video first, then audio; none for a type that is neither).
//! It walks every slot of that kind in order, and each slot that holds the
//! encoder is cleared and then the reference it held is released. A slot
//! cleared earlier is not visited again, and the walk does not stop at the
//! first match.
//!
//! Every read and write of the output and the encoder goes through
//! [`Output`], in the original's order, so the private layout, the atomic
//! and the release stay in C. `obs_encoder_destroy()` is its one caller in
//! libobs, after the last reference to the encoder is gone.
use crate::output_slots::{SlotKind, type_ok};
use core::ffi::CStr;

/// `obs_output_remove_encoder`: the name its NULL check logs.
pub const REMOVE_ENCODER: &CStr = c"obs_output_remove_encoder";
/// `obs_output_remove_encoder_internal`: the name its NULL check logs.
pub const REMOVE_ENCODER_INTERNAL: &CStr = c"obs_output_remove_encoder_internal";

/// One output and the encoder to remove from it, as the removal sees them.
pub trait Output {
    /// An encoder pointer, compared by identity.
    type Encoder: Copy + PartialEq;
    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `active(output)`: the loaded `active` atomic.
    fn active(&mut self) -> bool;
    /// `(int)encoder->info.type` of the encoder to remove.
    fn encoder_type(&mut self) -> i32;
    /// The encoder to remove.
    fn encoder(&self) -> Self::Encoder;
    /// `output->video_encoders[idx]` or `output->audio_encoders[idx]`.
    fn slot(&mut self, kind: SlotKind, idx: usize) -> Self::Encoder;
    /// The slot set to NULL.
    fn clear_slot(&mut self, kind: SlotKind, idx: usize);
    /// `obs_encoder_release(encoder)`.
    fn release(&mut self, encoder: Self::Encoder);
}

/// The slots of `kind` that hold the encoder are cleared, each then
/// released, in slot order.
fn clear_kind<O: Output>(output: &mut O, kind: SlotKind) {
    let encoder = output.encoder();
    for idx in 0..kind.count() {
        let held = output.slot(kind, idx);
        if held == encoder {
            output.clear_slot(kind, idx);
            output.release(held);
        }
    }
}

/// `obs_output_remove_encoder_internal(output, encoder)`.
pub fn remove_encoder_internal<O: Output>(output: &mut O) {
    if !output.valid(REMOVE_ENCODER_INTERNAL) {
        return;
    }

    // The C reads the type once per check: video, then (only when video
    // refused it) audio. The read has no side effect, so one read decides
    // both.
    let encoder_type = output.encoder_type();
    if type_ok(SlotKind::Video, encoder_type) {
        clear_kind(output, SlotKind::Video);
    } else if type_ok(SlotKind::Audio, encoder_type) {
        clear_kind(output, SlotKind::Audio);
    }
}

/// `obs_output_remove_encoder(output, encoder)`.
pub fn remove_encoder<O: Output>(output: &mut O) {
    if !output.valid(REMOVE_ENCODER) {
        return;
    }
    if output.active() {
        return;
    }

    remove_encoder_internal(output);
}
