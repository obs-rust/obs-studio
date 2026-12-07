//! `obs_output_remove_encoder()` and `obs_output_remove_encoder_internal()`
//! (hidden, #6259) over the live adapter
//! `libobs/obs-output-remove-encoder-fields.c.h`, which keeps the NULL check
//! and its diagnostic, the active load, the encoder's type, every slot read
//! and clear, and `obs_encoder_release()` in C.
use crate::output_remove_encoder::{Output, remove_encoder, remove_encoder_internal};
use crate::output_slots::SlotKind;
use ::core::ffi::{CStr, c_char, c_int, c_void};

unsafe extern "C" {
    fn obs_output_remove_encoder_entry_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_remove_encoder_entry_active(output: *const c_void) -> bool;
    fn obs_output_remove_encoder_entry_encoder_type(encoder: *const c_void) -> c_int;
    fn obs_output_remove_encoder_entry_slot(
        output: *const c_void,
        audio: bool,
        idx: usize,
    ) -> *mut c_void;
    fn obs_output_remove_encoder_entry_clear_slot(output: *mut c_void, audio: bool, idx: usize);
    fn obs_output_remove_encoder_entry_release(encoder: *mut c_void);
}

/// The caller's output, NULL only before [`Output::valid`] refuses it, and
/// the encoder to remove.
struct Live {
    output: *mut c_void,
    encoder: *mut c_void,
}

impl Output for Live {
    type Encoder = *mut c_void;
    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_remove_encoder_entry_valid(self.output, func.as_ptr()) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one;
        // the adapter loads the atomic.
        unsafe { obs_output_remove_encoder_entry_active(self.output) }
    }
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: the caller's encoder is live and not NULL, as the C
        // requires; the adapter reads its type.
        unsafe { obs_output_remove_encoder_entry_encoder_type(self.encoder) }
    }
    fn encoder(&self) -> *mut c_void {
        self.encoder
    }
    fn slot(&mut self, kind: SlotKind, idx: usize) -> *mut c_void {
        // SAFETY: as in active(); the core passes only indexes below the
        // kind's slot count.
        unsafe { obs_output_remove_encoder_entry_slot(self.output, kind == SlotKind::Audio, idx) }
    }
    fn clear_slot(&mut self, kind: SlotKind, idx: usize) {
        // SAFETY: as in slot().
        unsafe {
            obs_output_remove_encoder_entry_clear_slot(self.output, kind == SlotKind::Audio, idx);
        }
    }
    fn release(&mut self, encoder: *mut c_void) {
        // SAFETY: the encoder is the slot's own reference, just cleared, so
        // the release drops exactly the reference the slot held.
        unsafe { obs_output_remove_encoder_entry_release(encoder) }
    }
}

/// `void obs_output_remove_encoder_internal(struct obs_output *output,
/// struct obs_encoder *encoder)`.
///
/// # Safety
/// A non-NULL output is live, and the encoder is live and not NULL, as the
/// C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_remove_encoder_internal(
    output: *mut c_void,
    encoder: *mut c_void,
) {
    remove_encoder_internal(&mut Live { output, encoder });
}

/// `void obs_output_remove_encoder(struct obs_output *output,
/// struct obs_encoder *encoder)`.
///
/// # Safety
/// As [`obs_output_remove_encoder_internal`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_remove_encoder(output: *mut c_void, encoder: *mut c_void) {
    remove_encoder(&mut Live { output, encoder });
}
