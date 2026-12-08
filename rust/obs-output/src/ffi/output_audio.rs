//! `obs_output_audio()` (`EXPORT`, #5655) over the live adapter
//! `libobs/obs-output-audio-fields.c.h`, which keeps every field, the NULL
//! diagnostic, the encoded flag, the slot scan and `obs_encoder_audio()` in
//! C.
use crate::output_audio::{self as core, Output};
use ::core::ffi::c_void;

unsafe extern "C" {
    fn obs_output_audio_valid(output: *const c_void) -> bool;
    fn obs_output_audio_encoded(output: *const c_void) -> bool;
    fn obs_output_audio_own(output: *const c_void) -> *mut c_void;
    fn obs_output_audio_first_encoder(output: *const c_void, index: *mut usize) -> bool;
    fn obs_output_audio_encoder_audio(output: *const c_void, index: usize) -> *mut c_void;
}

/// An `audio_t *`, never NULL.
#[derive(Clone, Copy)]
pub struct Audio(*mut c_void);

fn audio_of(ptr: *mut c_void) -> Option<Audio> {
    (!ptr.is_null()).then_some(Audio(ptr))
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*const c_void);

impl Output for Live {
    type Audio = Audio;

    fn valid(&mut self) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_audio_valid(self.0) }
    }
    fn encoded(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one.
        unsafe { obs_output_audio_encoded(self.0) }
    }
    fn own_audio(&mut self) -> Option<Audio> {
        // SAFETY: as in encoded().
        audio_of(unsafe { obs_output_audio_own(self.0) })
    }
    fn first_encoder(&mut self) -> Option<usize> {
        let mut index = 0usize;
        // SAFETY: as in encoded(); `index` is a live local the adapter
        // writes only when it returns true.
        let found = unsafe { obs_output_audio_first_encoder(self.0, &raw mut index) };
        found.then_some(index)
    }
    fn encoder_audio(&mut self, index: usize) -> Option<Audio> {
        // SAFETY: as in encoded(); the index is the occupied slot the
        // adapter just returned, below MAX_OUTPUT_AUDIO_ENCODERS.
        audio_of(unsafe { obs_output_audio_encoder_audio(self.0, index) })
    }
}

/// `audio_t *obs_output_audio(const obs_output_t *output)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_audio(output: *const c_void) -> *mut c_void {
    core::audio(&mut Live(output)).map_or(::core::ptr::null_mut(), |audio| audio.0)
}
