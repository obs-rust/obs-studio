//! `obs_encoder_set_audio()` (`libobs/obs-encoder-set-audio.c.h`, #5653).
//!
//! The setter refuses a NULL encoder (the `obs_encoder_valid()`
//! diagnostic), then an encoder that is not an audio encoder, then an active
//! one, each with its warning naming the encoder. It has no initialized
//! refusal. Otherwise, with an audio it stores the audio as the media first,
//! then asks for its sample rate and stores 1 over that rate as the timebase
//! ([`crate::encoder_bind::audio_timebase`]); without one it clears the
//! media and stores 0 over 0.
//!
//! Every read and write of the encoder goes through [`Encoder`], in the
//! original's order, so the private layout stays in C.
use crate::encoder_bind::{audio_timebase, not_audio};
use core::ffi::CStr;

/// The type refusal.
pub const NOT_AUDIO: &CStr = c"obs_encoder_set_audio: encoder '%s' is not an audio encoder";
/// The active refusal.
pub const ACTIVE: &CStr =
    c"encoder '%s': Cannot apply a new audio_t object while the encoder is active";

/// One encoder, as the setter sees it.
pub trait Encoder {
    /// An audio (`audio_t *`), never NULL.
    type Audio: Copy;

    /// `obs_encoder_valid(encoder, "obs_encoder_set_audio")`: false, after
    /// its debug log, for a NULL encoder.
    fn valid(&mut self) -> bool;
    /// `info.type`.
    fn kind(&mut self) -> i32;
    /// `encoder_active()`.
    fn active(&mut self) -> bool;
    /// `blog(LOG_WARNING, format, obs_encoder_get_name(encoder))`.
    fn warn(&mut self, format: &'static CStr);
    /// `media = audio`.
    fn set_media(&mut self, audio: Option<Self::Audio>);
    /// `audio_output_get_sample_rate(audio)`.
    fn sample_rate(&mut self, audio: Self::Audio) -> u32;
    /// `timebase_num` and `timebase_den`.
    fn set_timebase(&mut self, num: u32, den: u32);
}

/// `obs_encoder_set_audio(encoder, audio)`.
pub fn set_audio<E: Encoder>(encoder: &mut E, audio: Option<E::Audio>) {
    if !encoder.valid() {
        return;
    }
    if not_audio(encoder.kind()) {
        encoder.warn(NOT_AUDIO);
        return;
    }
    if encoder.active() {
        encoder.warn(ACTIVE);
        return;
    }
    if let Some(audio) = audio {
        encoder.set_media(Some(audio));
        let timebase = audio_timebase(true, encoder.sample_rate(audio));
        encoder.set_timebase(timebase.num, timebase.den);
    } else {
        encoder.set_media(None);
        let timebase = audio_timebase(false, 0);
        encoder.set_timebase(timebase.num, timebase.den);
    }
}
