//! `obs_output_initialize_encoders()` (`EXPORT`, #6212) over the live
//! adapter `libobs/obs-output-initialize-encoders-fields.c.h`, which keeps
//! every field, the NULL check and its diagnostic, the flag check and its
//! warning, the encoder initialization and the last-error copy in C.
use crate::output_initialize_encoders::{Output, initialize_encoders};
use ::core::ffi::{CStr, c_char, c_void};
use ::core::ptr::NonNull;

unsafe extern "C" {
    fn obs_output_initialize_encoders_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_initialize_encoders_flag(
        output: *const c_void,
        func: *const c_char,
        inverse_log: bool,
    ) -> bool;
    fn obs_output_initialize_encoders_active(output: *const c_void) -> bool;
    fn obs_output_initialize_encoders_delay_active(output: *const c_void) -> bool;
    fn obs_output_initialize_encoders_flags(output: *const c_void) -> u32;
    fn obs_output_initialize_encoders_video_slots() -> usize;
    fn obs_output_initialize_encoders_audio_slots() -> usize;
    fn obs_output_initialize_encoders_video(output: *const c_void, idx: usize) -> *mut c_void;
    fn obs_output_initialize_encoders_audio(output: *const c_void, idx: usize) -> *mut c_void;
    fn obs_output_initialize_encoders_init(encoder: *mut c_void) -> bool;
    fn obs_output_initialize_encoders_take_error(output: *mut c_void, encoder: *mut c_void);
}

/// An `obs_encoder_t *` held in one of the output's slots, never NULL.
#[derive(Clone, Copy)]
pub struct Encoder(NonNull<c_void>);

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    type Encoder = Encoder;

    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_initialize_encoders_valid(self.0, func.as_ptr()) }
    }
    fn flag_encoded(&mut self, func: &'static CStr) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one.
        unsafe { obs_output_initialize_encoders_flag(self.0, func.as_ptr(), false) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in flag_encoded(); the adapter loads the atomic flag.
        unsafe { obs_output_initialize_encoders_active(self.0) }
    }
    fn delay_active(&mut self) -> bool {
        // SAFETY: as in active().
        unsafe { obs_output_initialize_encoders_delay_active(self.0) }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in flag_encoded().
        unsafe { obs_output_initialize_encoders_flags(self.0) }
    }
    fn video_slots(&self) -> usize {
        // SAFETY: returns a constant.
        unsafe { obs_output_initialize_encoders_video_slots() }
    }
    fn audio_slots(&self) -> usize {
        // SAFETY: returns a constant.
        unsafe { obs_output_initialize_encoders_audio_slots() }
    }
    fn video_encoder(&mut self, index: usize) -> Option<Encoder> {
        // SAFETY: as in flag_encoded(); the core asks only below
        // video_slots().
        NonNull::new(unsafe { obs_output_initialize_encoders_video(self.0, index) }).map(Encoder)
    }
    fn audio_encoder(&mut self, index: usize) -> Option<Encoder> {
        // SAFETY: as in video_encoder(), below audio_slots().
        NonNull::new(unsafe { obs_output_initialize_encoders_audio(self.0, index) }).map(Encoder)
    }
    fn initialize(&mut self, encoder: Encoder) -> bool {
        // SAFETY: an output's slot holds a reference to a live encoder.
        unsafe { obs_output_initialize_encoders_init(encoder.0.as_ptr()) }
    }
    fn take_last_error(&mut self, encoder: Encoder) {
        // SAFETY: as in flag_encoded() and initialize().
        unsafe { obs_output_initialize_encoders_take_error(self.0, encoder.0.as_ptr()) }
    }
}

/// `bool obs_output_initialize_encoders(obs_output_t *output,
/// uint32_t flags)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires, and its encoder slots hold
/// live encoders.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_initialize_encoders(output: *mut c_void, flags: u32) -> bool {
    initialize_encoders(&mut Live(output), flags)
}
