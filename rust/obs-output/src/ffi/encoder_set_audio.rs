//! `obs_encoder_set_audio()` (`EXPORT`, #5653) over the live adapter
//! `libobs/obs-encoder-set-audio-fields.c.h`, which keeps the other fields, the
//! NULL diagnostic, the name lookup and the sample rate call in C.
use crate::encoder_set_audio::{self as core, Encoder};
use ::core::ffi::{CStr, c_char, c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;
use obs_core::ffi::encoder_timebase::EncoderTimebase;

/// `LOG_WARNING`.
const LOG_WARNING: c_int = 200;

unsafe extern "C" {
    fn obs_encoder_set_audio_valid(encoder: *mut c_void) -> bool;
    fn obs_encoder_set_audio_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_set_audio_name(encoder: *const c_void) -> *const c_char;
    fn obs_encoder_set_audio_sample_rate(audio: *const c_void) -> u32;
    fn blog(level: c_int, format: *const c_char, ...);
}

/// An `audio_t *`, never NULL.
#[derive(Clone, Copy)]
pub struct Audio(*mut c_void);

/// The caller's encoder; NULL only before [`Encoder::valid`] refuses it.
struct Live(*mut c_void);

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the caller's live encoder, which valid() found not to be NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.0)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the caller's live encoder, which valid() found not to be NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.0)) }
    }

    /// The encoder's timebase and frame rate divisor.
    #[inline]
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: the caller's live encoder, which valid() found not to be NULL,
        // held for writing.
        unsafe { EncoderTimebase::of(NonNull::new_unchecked(self.0)) }
    }
}

impl Encoder for Live {
    type Audio = Audio;

    fn valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_encoder_set_audio_valid(self.0) }
    }
    fn kind(&mut self) -> i32 {
        // SAFETY: valid() passed, so the encoder is the caller's live one.
        unsafe { obs_encoder_set_audio_type(self.0) }
    }
    fn active(&mut self) -> bool {
        self.state().active()
    }
    fn warn(&mut self, format: &'static CStr) {
        // SAFETY: as in kind(); the name is borrowed for this synchronous
        // call, and every format takes one string.
        unsafe {
            let name = obs_encoder_set_audio_name(self.0);
            blog(LOG_WARNING, format.as_ptr(), name);
        }
    }
    fn set_media(&mut self, audio: Option<Audio>) {
        let audio = audio.map_or(::core::ptr::null_mut(), |audio| audio.0);
        self.media_owner().set_media(audio);
    }
    fn sample_rate(&mut self, audio: Audio) -> u32 {
        // SAFETY: the audio is the caller's live, non-NULL audio_t.
        unsafe { obs_encoder_set_audio_sample_rate(audio.0) }
    }
    fn set_timebase(&mut self, num: u32, den: u32) {
        self.timebase().set(num, den);
    }
}

/// `void obs_encoder_set_audio(obs_encoder_t *encoder, audio_t *audio)`.
///
/// # Safety
/// A non-NULL encoder is live and held for writing, as the C requires; a
/// non-NULL audio is a live `audio_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_audio(encoder: *mut c_void, audio: *mut c_void) {
    let audio = (!audio.is_null()).then_some(Audio(audio));
    core::set_audio(&mut Live(encoder), audio);
}
