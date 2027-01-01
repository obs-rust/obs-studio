//! Borrowed audio field addresses; the encoder layout remains owned by C. The
//! sample rate and the frame size go through their owner ([`EncoderAudioFormat`]), and
//! so does the media ([`EncoderMedia`], #7706).
use crate::encoder_audio_getters;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::encoder_audio_format::EncoderAudioFormat;
use obs_core::ffi::encoder_media::EncoderMedia;

#[repr(C)]
pub struct AudioFields {
    pub kind: *const c_int,
    pub mixer_index: *const usize,
    pub name: *const *mut c_char,
}
unsafe extern "C" {
    fn obs_encoder_audio_getters_fields(encoder: *const c_void) -> AudioFields;
    fn audio_output_get_sample_rate(audio: *const c_void) -> u32;
    fn blog(level: c_int, format: *const c_char, ...);
}
/// The audio format of `encoder`, `None` when it is NULL.
///
/// # Safety
/// A non-null encoder is live, and no setup of it runs meanwhile.
unsafe fn format(encoder: *const c_void) -> Option<EncoderAudioFormat> {
    // SAFETY: the caller's live encoder; the value is only read.
    NonNull::new(encoder.cast_mut()).map(|encoder| unsafe { EncoderAudioFormat::of(encoder) })
}
impl AudioFields {
    unsafe fn rate_values(
        &self,
        media: *mut c_void,
        rate: Option<u32>,
    ) -> Option<(i32, bool, u32)> {
        // SAFETY: all pointers borrow readable fields of the live encoder, or are null.
        unsafe {
            self.kind
                .as_ref()
                .copied()
                .zip(rate)
                .map(|(kind, rate)| (kind, !media.is_null(), rate))
        }
    }
    unsafe fn size_values(&self, size: Option<usize>) -> Option<(i32, usize)> {
        // SAFETY: the pointer borrows a readable field of the live encoder, or is null.
        unsafe { self.kind.as_ref().copied() }.zip(size)
    }
    fn log(&self, level: c_int, format: &'static CStr) {
        // SAFETY: the name field is loaded atomically (#8027); a NULL encoder
        // borrows a NULL field, and null diagnostics ignore the extra argument.
        let name = unsafe {
            if self.name.is_null() {
                core::ptr::null_mut()
            } else {
                (*self.name.cast::<core::sync::atomic::AtomicPtr<c_char>>())
                    .load(core::sync::atomic::Ordering::Acquire)
            }
        };
        // SAFETY: blog runs synchronously; the rename cache keeps the loaded name alive.
        unsafe { blog(level, format.as_ptr(), name) };
    }
}
/// # Safety
/// A non-null encoder and its media must stay live and readable under the original getter's synchronization contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_sample_rate(encoder: *const c_void) -> u32 {
    // SAFETY: the adapter borrows fields from the caller's live encoder, or returns nulls.
    let fields = unsafe { obs_encoder_audio_getters_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    let rate = unsafe { format(encoder) }.map(|format| format.sample_rate());
    // SAFETY: the caller's live encoder, or NULL.
    let media =
        unsafe { EncoderMedia::of_ptr(encoder) }.map_or(core::ptr::null_mut(), |own| own.media());
    // SAFETY: fields stay readable; media is accessed only on the audio media route.
    unsafe {
        encoder_audio_getters::sample_rate(
            fields.rate_values(media, rate),
            || audio_output_get_sample_rate(media),
            |l, f| fields.log(l, f),
        )
    }
}
/// # Safety
/// A non-null encoder must stay live with readable fields during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_frame_size(encoder: *const c_void) -> usize {
    // SAFETY: the adapter borrows fields from the caller's live encoder, or returns nulls.
    let fields = unsafe { obs_encoder_audio_getters_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    let size = unsafe { format(encoder) }.map(|format| format.frame_size());
    // SAFETY: the type field stays readable for this call.
    encoder_audio_getters::frame_size(unsafe { fields.size_values(size) }, |l, f| fields.log(l, f))
}
/// # Safety
/// A non-null encoder must stay live with readable fields during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_mixer_index(encoder: *const c_void) -> usize {
    // SAFETY: the adapter borrows fields from the caller's live encoder, or returns nulls.
    let fields = unsafe { obs_encoder_audio_getters_fields(encoder) };
    // SAFETY: the mixer-index field stays readable for this call, or is null.
    let index = unsafe { fields.mixer_index.as_ref() }.copied();
    // SAFETY: so does the type field.
    encoder_audio_getters::mixer_index(unsafe { fields.size_values(index) }, |l, f| {
        fields.log(l, f)
    })
}
