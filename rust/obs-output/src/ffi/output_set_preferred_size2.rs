//! `obs_output_set_preferred_size2()` (`EXPORT`, #6218) over the live adapter
//! `libobs/obs-output-set-preferred-size2-fields.c.h`, which keeps every
//! field, the NULL check and its diagnostic, the flag checks, the active
//! warning and the encoder call in C.
use crate::output_set_preferred_size2::{Output, set_preferred_size2};
use ::core::ffi::{CStr, c_char, c_void};
use ::core::ptr::NonNull;

unsafe extern "C" {
    fn obs_output_set_preferred_size2_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_set_preferred_size2_flag_video(
        output: *const c_void,
        func: *const c_char,
    ) -> bool;
    fn obs_output_set_preferred_size2_active(output: *const c_void) -> bool;
    fn obs_output_set_preferred_size2_warn_active(output: *const c_void);
    fn obs_output_set_preferred_size2_store(output: *mut c_void, width: u32, height: u32);
    fn obs_output_set_preferred_size2_flag_encoded(output: *const c_void) -> bool;
    fn obs_output_set_preferred_size2_slot(output: *const c_void, idx: usize) -> *mut c_void;
    fn obs_output_set_preferred_size2_scale(encoder: *mut c_void, width: u32, height: u32);
}

/// An `obs_encoder_t *` held in one of the output's video slots, never NULL.
#[derive(Clone, Copy)]
pub struct Encoder(NonNull<c_void>);

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    type Encoder = Encoder;

    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_set_preferred_size2_valid(self.0, func.as_ptr()) }
    }
    fn flag_video(&mut self, func: &'static CStr) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one.
        unsafe { obs_output_set_preferred_size2_flag_video(self.0, func.as_ptr()) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in flag_video(); the adapter loads the atomic flag.
        unsafe { obs_output_set_preferred_size2_active(self.0) }
    }
    fn warn_active(&mut self) {
        // SAFETY: as in flag_video(); the adapter reads the output's name.
        unsafe { obs_output_set_preferred_size2_warn_active(self.0) }
    }
    fn store_scaled(&mut self, width: u32, height: u32) {
        // SAFETY: as in flag_video().
        unsafe { obs_output_set_preferred_size2_store(self.0, width, height) }
    }
    fn flag_encoded(&mut self) -> bool {
        // SAFETY: as in flag_video().
        unsafe { obs_output_set_preferred_size2_flag_encoded(self.0) }
    }
    fn slot(&mut self, idx: usize) -> Option<Encoder> {
        // SAFETY: as in flag_video(); the core asks only for a video slot
        // index (below MAX_OUTPUT_VIDEO_ENCODERS).
        NonNull::new(unsafe { obs_output_set_preferred_size2_slot(self.0, idx) }).map(Encoder)
    }
    fn set_scaled_size(&mut self, encoder: Encoder, width: u32, height: u32) {
        // SAFETY: an occupied slot holds a live encoder, as the C assumes.
        unsafe { obs_output_set_preferred_size2_scale(encoder.0.as_ptr(), width, height) }
    }
}

/// `void obs_output_set_preferred_size2(obs_output_t *output, uint32_t width,
/// uint32_t height, size_t idx)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires, and its occupied video
/// slots hold live encoders.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_set_preferred_size2(
    output: *mut c_void,
    width: u32,
    height: u32,
    idx: usize,
) {
    set_preferred_size2(&mut Live(output), width, height, idx);
}
