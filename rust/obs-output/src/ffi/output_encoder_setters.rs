//! `obs_output_set_video_encoder2()`, `obs_output_set_video_encoder()` and
//! `obs_output_set_audio_encoder()` (`EXPORT`, #6200) over the live adapter
//! `libobs/obs-output-encoder-setters-fields.c.h`, which keeps every field,
//! the NULL and flag checks with their logs, the encoder reference counting
//! and output links, the caption tracks and the scaled size call in C.
use crate::output_encoder_setters::{
    AUDIO_ACTIVE, Output, VIDEO_ACTIVE, set_audio_encoder, set_video_encoder, set_video_encoder2,
};
use crate::output_slots::SlotKind;
use ::core::ffi::{CStr, c_char, c_int, c_void};
use ::core::ptr::{NonNull, null_mut};

/// `LOG_WARNING`.
const LOG_WARNING: c_int = 200;

unsafe extern "C" {
    fn obs_output_encoder_setters_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_encoder_setters_flag_encoded(
        output: *const c_void,
        func: *const c_char,
        inverse: bool,
    ) -> bool;
    fn obs_output_encoder_setters_flag_kind(
        output: *const c_void,
        video: bool,
        func: *const c_char,
    ) -> bool;
    fn obs_output_encoder_setters_type(encoder: *const c_void) -> c_int;
    fn obs_output_encoder_setters_active(output: *const c_void) -> bool;
    fn obs_output_encoder_setters_name(output: *const c_void) -> *const c_char;
    fn obs_output_encoder_setters_flags(output: *const c_void) -> u32;
    fn obs_output_encoder_setters_slot(
        output: *const c_void,
        video: bool,
        idx: usize,
    ) -> *mut c_void;
    fn obs_output_encoder_setters_store(
        output: *mut c_void,
        video: bool,
        idx: usize,
        encoder: *mut c_void,
    );
    fn obs_output_encoder_setters_remove(encoder: *mut c_void, output: *mut c_void);
    fn obs_output_encoder_setters_release(encoder: *mut c_void);
    fn obs_output_encoder_setters_get_ref(encoder: *mut c_void) -> *mut c_void;
    fn obs_output_encoder_setters_add(encoder: *mut c_void, output: *mut c_void);
    fn obs_output_encoder_setters_destroy_caption(output: *mut c_void, idx: usize);
    fn obs_output_encoder_setters_create_caption(output: *mut c_void, idx: usize);
    fn obs_output_encoder_setters_clear_caption(output: *mut c_void, idx: usize);
    fn obs_output_encoder_setters_scaled_width(output: *const c_void) -> u32;
    fn obs_output_encoder_setters_scaled_height(output: *const c_void) -> u32;
    fn obs_output_encoder_setters_set_scaled_size(encoder: *mut c_void, width: u32, height: u32);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// An `obs_encoder_t *`, never NULL.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Encoder(NonNull<c_void>);

fn wrap(ptr: *mut c_void) -> Option<Encoder> {
    NonNull::new(ptr).map(Encoder)
}

fn raw(encoder: Option<Encoder>) -> *mut c_void {
    encoder.map_or(null_mut(), |e| e.0.as_ptr())
}

/// The C's `(int)idx` on the targets OBS supports: the low 32 bits, as two's
/// complement.
fn as_int(idx: usize) -> c_int {
    let low = u32::try_from(idx & 0xFFFF_FFFF).unwrap_or(0);
    c_int::from_ne_bytes(low.to_ne_bytes())
}

fn video(kind: SlotKind) -> bool {
    kind == SlotKind::Video
}

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    type Encoder = Encoder;

    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_encoder_setters_valid(self.0, func.as_ptr()) }
    }
    fn flag_encoded(&mut self, func: &'static CStr) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one.
        unsafe { obs_output_encoder_setters_flag_encoded(self.0, func.as_ptr(), false) }
    }
    fn flag_kind(&mut self, kind: SlotKind, func: &'static CStr) -> bool {
        // SAFETY: as in flag_encoded().
        unsafe { obs_output_encoder_setters_flag_kind(self.0, video(kind), func.as_ptr()) }
    }
    fn encoder_type(&mut self, encoder: Encoder) -> i32 {
        // SAFETY: the caller's non-NULL encoder is live.
        unsafe { obs_output_encoder_setters_type(encoder.0.as_ptr()) }
    }
    fn warn(&mut self, format: &'static CStr) {
        // SAFETY: the type refusals take no argument.
        unsafe { blog(LOG_WARNING, format.as_ptr()) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in flag_encoded(); the adapter loads the atomic flag.
        unsafe { obs_output_encoder_setters_active(self.0) }
    }
    fn warn_active(&mut self, kind: SlotKind, func: &'static CStr, idx: usize) {
        // SAFETY: as in flag_encoded(); the name is borrowed for this
        // synchronous call and each format takes exactly these arguments.
        unsafe {
            let name = obs_output_encoder_setters_name(self.0);
            match kind {
                SlotKind::Video => blog(LOG_WARNING, VIDEO_ACTIVE.as_ptr(), func.as_ptr(), name),
                SlotKind::Audio => blog(
                    LOG_WARNING,
                    AUDIO_ACTIVE.as_ptr(),
                    func.as_ptr(),
                    as_int(idx),
                    name,
                ),
            }
        }
    }
    fn flags(&mut self) -> u32 {
        // SAFETY: as in flag_encoded().
        unsafe { obs_output_encoder_setters_flags(self.0) }
    }
    fn slot(&mut self, kind: SlotKind, idx: usize) -> Option<Encoder> {
        // SAFETY: as in flag_encoded(); the core asks only after index_ok(),
        // so idx is below the kind's slot count.
        wrap(unsafe { obs_output_encoder_setters_slot(self.0, video(kind), idx) })
    }
    fn remove_output(&mut self, encoder: Option<Encoder>) {
        // SAFETY: the slot's encoder is NULL or one the output holds a
        // reference to; obs_encoder_remove_output() accepts NULL.
        unsafe { obs_output_encoder_setters_remove(raw(encoder), self.0) }
    }
    fn release(&mut self, encoder: Option<Encoder>) {
        // SAFETY: drops the output's own reference; NULL is a no-op.
        unsafe { obs_output_encoder_setters_release(raw(encoder)) }
    }
    fn get_ref(&mut self, encoder: Option<Encoder>) -> Option<Encoder> {
        // SAFETY: the caller's encoder is NULL or live; the reference is
        // NULL for one being destroyed.
        wrap(unsafe { obs_output_encoder_setters_get_ref(raw(encoder)) })
    }
    fn store(&mut self, kind: SlotKind, idx: usize, encoder: Option<Encoder>) {
        // SAFETY: as in slot(); the caller holds the output for writing.
        unsafe { obs_output_encoder_setters_store(self.0, video(kind), idx, raw(encoder)) }
    }
    fn add_output(&mut self, encoder: Option<Encoder>) {
        // SAFETY: the stored encoder is NULL or referenced by the output;
        // obs_encoder_add_output() accepts NULL.
        unsafe { obs_output_encoder_setters_add(raw(encoder), self.0) }
    }
    fn destroy_caption(&mut self, idx: usize) {
        // SAFETY: as in store(); idx is a video slot.
        unsafe { obs_output_encoder_setters_destroy_caption(self.0, idx) }
    }
    fn create_caption(&mut self, idx: usize) {
        // SAFETY: as in destroy_caption().
        unsafe { obs_output_encoder_setters_create_caption(self.0, idx) }
    }
    fn clear_caption(&mut self, idx: usize) {
        // SAFETY: as in destroy_caption().
        unsafe { obs_output_encoder_setters_clear_caption(self.0, idx) }
    }
    fn scaled_width(&mut self) -> u32 {
        // SAFETY: as in flag_encoded().
        unsafe { obs_output_encoder_setters_scaled_width(self.0) }
    }
    fn scaled_height(&mut self) -> u32 {
        // SAFETY: as in flag_encoded().
        unsafe { obs_output_encoder_setters_scaled_height(self.0) }
    }
    fn set_scaled_size(&mut self, encoder: Encoder, width: u32, height: u32) {
        // SAFETY: the stored encoder is live and referenced by the output.
        unsafe { obs_output_encoder_setters_set_scaled_size(encoder.0.as_ptr(), width, height) }
    }
}

/// `void obs_output_set_video_encoder2(obs_output_t *output,
/// obs_encoder_t *encoder, size_t idx)`.
///
/// # Safety
/// A non-NULL output is live and held for writing, as the C requires; a
/// non-NULL encoder is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_set_video_encoder2(
    output: *mut c_void,
    encoder_t: *mut c_void,
    idx: usize,
) {
    set_video_encoder2(&mut Live(output), wrap(encoder_t), idx);
}

/// `void obs_output_set_video_encoder(obs_output_t *output,
/// obs_encoder_t *encoder)`.
///
/// # Safety
/// As [`obs_output_set_video_encoder2`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_set_video_encoder(output: *mut c_void, encoder_t: *mut c_void) {
    set_video_encoder(&mut Live(output), wrap(encoder_t));
}

/// `void obs_output_set_audio_encoder(obs_output_t *output,
/// obs_encoder_t *encoder, size_t idx)`.
///
/// # Safety
/// As [`obs_output_set_video_encoder2`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_set_audio_encoder(
    output: *mut c_void,
    encoder_t: *mut c_void,
    idx: usize,
) {
    set_audio_encoder(&mut Live(output), wrap(encoder_t), idx);
}
