//! `obs_encoder_set_video()` and `encoder_set_video()`
//! (`libobs/obs-encoder-set-video.c.h`, #6153).
//!
//! The public setter refuses a NULL encoder (the `obs_encoder_valid()`
//! diagnostic), then an encoder that is not a video encoder, then an active
//! one, then an initialized one, each with its warning naming the encoder,
//! and otherwise binds the video. The binding, which `obs-encoder.c.h`'s
//! video mix and rebinding paths also call, frees the encoder's frame rate
//! divisor output when it has one, then with a video asks for the video's
//! info, stores the video as the media, the frame period as the timebase
//! ([`crate::encoder_bind::video_timebase`]) and, when the divisor is not 0
//! ([`crate::encoder_bind::divisor_override`]), a new divisor output; without
//! a video it clears the media and stores a 0 over 0 timebase.
//!
//! Every read and write of the encoder goes through [`Encoder`], in the
//! original's order, so the private layout stays in C.
use crate::encoder_bind::{divisor_override, video_timebase};
use core::ffi::CStr;

/// The type refusal.
pub const NOT_VIDEO: &CStr = c"obs_encoder_set_video: encoder '%s' is not a video encoder";
/// The active refusal.
pub const ACTIVE: &CStr =
    c"encoder '%s': Cannot apply a new video_t object while the encoder is active";
/// The initialized refusal.
pub const INITIALIZED: &CStr =
    c"encoder '%s': Cannot apply a new video_t object after the encoder has been initialized";

/// One encoder, as the setter and the binding see it.
pub trait Encoder {
    /// A video (`video_t *`), never NULL.
    type Video: Copy;

    /// `obs_encoder_valid(encoder, "obs_encoder_set_video")`: false, after
    /// its debug log, for a NULL encoder.
    fn valid(&mut self) -> bool;
    /// `info.type`.
    fn kind(&mut self) -> i32;
    /// `encoder_active()`.
    fn active(&mut self) -> bool;
    /// `initialized`.
    fn initialized(&mut self) -> bool;
    /// `blog(LOG_WARNING, format, obs_encoder_get_name(encoder))`.
    fn warn(&mut self, format: &'static CStr);
    /// `fps_override` is not NULL.
    fn has_override(&mut self) -> bool;
    /// `video_output_free_frame_rate_divisor(fps_override)`, then
    /// `fps_override = NULL`.
    fn free_override(&mut self);
    /// `video_output_get_info(video)`'s `fps_num` and `fps_den`.
    fn fps(&mut self, video: Self::Video) -> (u32, u32);
    /// `media = video`.
    fn set_media(&mut self, video: Option<Self::Video>);
    /// `timebase_num` and `timebase_den`.
    fn set_timebase(&mut self, num: u32, den: u32);
    /// `frame_rate_divisor`.
    fn divisor(&mut self) -> u32;
    /// `fps_override = video_output_create_with_frame_rate_divisor(video,
    /// divisor)`.
    fn create_override(&mut self, video: Self::Video, divisor: u32);
}

/// `obs_encoder_set_video(encoder, video)`.
pub fn set_video<E: Encoder>(encoder: &mut E, video: Option<E::Video>) {
    if !encoder.valid() {
        return;
    }
    if crate::encoder_audio_start::not_video(encoder.kind()) {
        encoder.warn(NOT_VIDEO);
        return;
    }
    if encoder.active() {
        encoder.warn(ACTIVE);
        return;
    }
    if encoder.initialized() {
        encoder.warn(INITIALIZED);
        return;
    }
    bind(encoder, video);
}

/// `encoder_set_video(encoder, video)`.
pub fn bind<E: Encoder>(encoder: &mut E, video: Option<E::Video>) {
    if encoder.has_override() {
        encoder.free_override();
    }
    if let Some(video) = video {
        let (fps_num, fps_den) = encoder.fps(video);
        encoder.set_media(Some(video));
        let timebase = video_timebase(true, fps_num, fps_den);
        encoder.set_timebase(timebase.num, timebase.den);
        let divisor = encoder.divisor();
        if divisor_override(divisor) {
            encoder.create_override(video, divisor);
        }
    } else {
        encoder.set_media(None);
        let timebase = video_timebase(false, 0, 0);
        encoder.set_timebase(timebase.num, timebase.den);
    }
}
