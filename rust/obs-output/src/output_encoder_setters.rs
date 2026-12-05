//! `obs_output_set_video_encoder2()`, `obs_output_set_video_encoder()` and
//! `obs_output_set_audio_encoder()` (`libobs/obs-output-set-video-encoder.c.h`
//! and `libobs/obs-output-set-audio-encoder.c.h`, #6200).
//!
//! Each setter refuses, in this order: a NULL output (the
//! `obs_output_valid()` diagnostic), an output that is not encoded, then one
//! without the video or audio flag (the `log_flag_*` checks, which log as
//! they test), an encoder whose type does not fit the slots
//! ([`crate::output_slots::type_ok`], asked only for an encoder that is not
//! NULL), an active output (a warning naming the setter, for audio the
//! index, and the output), and an index the flags do not allow
//! ([`crate::output_slots::index_ok`], silently). It does nothing when the
//! slot already holds the encoder. Otherwise the old encoder is detached from
//! the output and released, the slot takes a new reference to the encoder
//! (NULL for an encoder that is being destroyed) and the stored encoder is
//! attached.
//!
//! The video setter then replaces the slot's caption track: the old one is
//! destroyed, and a new one is created when the stored slot is not NULL
//! (decided on the stored slot, not the argument), else the track is
//! cleared. At the default index ([`crate::output_slots::default_index`]),
//! with an encoder stored and both scaled axes set
//! ([`crate::output_slots::scaled_axis_set`], the height asked only when the
//! width is set), the encoder takes the output's scaled size.
//!
//! `obs_output_set_video_encoder()` is the video setter at index 0, behind
//! its own NULL check.
//!
//! Every read and write of the output and the encoders goes through
//! [`Output`], in the original's order, so the private layout, the
//! reference counting and the caption tracks stay in C.
use crate::output_slots::SlotKind;
use core::ffi::CStr;

/// `obs_output_set_video_encoder`: the name its NULL check logs.
pub const SET_VIDEO: &CStr = c"obs_output_set_video_encoder";
/// `obs_output_set_video_encoder2`: the name its checks log.
pub const SET_VIDEO2: &CStr = c"obs_output_set_video_encoder2";
/// `obs_output_set_audio_encoder`: the name its checks log.
pub const SET_AUDIO: &CStr = c"obs_output_set_audio_encoder";

/// The video type refusal, no argument.
pub const NOT_VIDEO: &CStr = c"obs_output_set_video_encoder: encoder passed is not a video encoder";
/// The audio type refusal, no argument.
pub const NOT_AUDIO: &CStr =
    c"obs_output_set_audio_encoder: encoder passed is not an audio encoder";
/// The video active refusal: the setter's name and the output's name.
pub const VIDEO_ACTIVE: &CStr =
    c"%s: tried to set video encoder on output \"%s\" while the output is still active!";
/// The audio active refusal: the setter's name, the index as an `int` and
/// the output's name.
pub const AUDIO_ACTIVE: &CStr =
    c"%s: tried to set audio encoder %d on output \"%s\" while the output is still active!";

/// One output, as the encoder setters see it.
pub trait Output {
    /// An encoder (`obs_encoder_t *`), never NULL.
    type Encoder: Copy + PartialEq;

    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `log_flag_encoded(output, func, false)`: the output is encoded, else
    /// a warning.
    fn flag_encoded(&mut self, func: &'static CStr) -> bool;
    /// `log_flag_video(output, func)` or `log_flag_audio(output, func)`.
    fn flag_kind(&mut self, kind: SlotKind, func: &'static CStr) -> bool;
    /// `encoder->info.type`.
    fn encoder_type(&mut self, encoder: Self::Encoder) -> i32;
    /// `blog(LOG_WARNING, format)`.
    fn warn(&mut self, format: &'static CStr);
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// The active refusal: `blog(LOG_WARNING, VIDEO_ACTIVE, func, name)` or
    /// `blog(LOG_WARNING, AUDIO_ACTIVE, func, (int)idx, name)`.
    fn warn_active(&mut self, kind: SlotKind, func: &'static CStr, idx: usize);
    /// `info.flags`.
    fn flags(&mut self) -> u32;
    /// `video_encoders[idx]` or `audio_encoders[idx]`; `idx` is in range.
    fn slot(&mut self, kind: SlotKind, idx: usize) -> Option<Self::Encoder>;
    /// `obs_encoder_remove_output(encoder, output)`.
    fn remove_output(&mut self, encoder: Option<Self::Encoder>);
    /// `obs_encoder_release(encoder)`.
    fn release(&mut self, encoder: Option<Self::Encoder>);
    /// `obs_encoder_get_ref(encoder)`.
    fn get_ref(&mut self, encoder: Option<Self::Encoder>) -> Option<Self::Encoder>;
    /// The slot's store.
    fn store(&mut self, kind: SlotKind, idx: usize, encoder: Option<Self::Encoder>);
    /// `obs_encoder_add_output(encoder, output)`.
    fn add_output(&mut self, encoder: Option<Self::Encoder>);
    /// `destroy_caption_track(&caption_tracks[idx])`.
    fn destroy_caption(&mut self, idx: usize);
    /// `caption_tracks[idx] = create_caption_track()`.
    fn create_caption(&mut self, idx: usize);
    /// `caption_tracks[idx] = NULL`.
    fn clear_caption(&mut self, idx: usize);
    /// `scaled_width`.
    fn scaled_width(&mut self) -> u32;
    /// `scaled_height`.
    fn scaled_height(&mut self) -> u32;
    /// `obs_encoder_set_scaled_size(encoder, width, height)`.
    fn set_scaled_size(&mut self, encoder: Self::Encoder, width: u32, height: u32);
}

/// `obs_output_set_video_encoder(output, encoder)`.
pub fn set_video_encoder<O: Output>(output: &mut O, encoder: Option<O::Encoder>) {
    let _ = (output, encoder);
    todo!("#6200 GREEN")
}

/// `obs_output_set_video_encoder2(output, encoder, idx)`.
pub fn set_video_encoder2<O: Output>(output: &mut O, encoder: Option<O::Encoder>, idx: usize) {
    let _ = (output, encoder, idx);
    todo!("#6200 GREEN")
}

/// `obs_output_set_audio_encoder(output, encoder, idx)`.
pub fn set_audio_encoder<O: Output>(output: &mut O, encoder: Option<O::Encoder>, idx: usize) {
    let _ = (output, encoder, idx);
    todo!("#6200 GREEN")
}
