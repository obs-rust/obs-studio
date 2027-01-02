//! Borrowed field addresses from the real private encoder, never a mirrored layout.
//! The scaled size and the media go through their owners ([`EncoderVideoRequest`] and
//! [`EncoderMedia`], #7706).
use crate::encoder_dimensions;
use core::ffi::{CStr, c_char, c_int, c_void};
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

#[repr(C)]
pub struct DimensionFields {
    pub kind: *const c_int,
    pub name: *const *mut c_char,
}
unsafe extern "C" {
    fn obs_encoder_dimensions_fields(encoder: *const c_void) -> DimensionFields;
    fn blog(level: c_int, format: *const c_char, ...);
    fn video_output_get_width(video: *const c_void) -> u32;
    fn video_output_get_height(video: *const c_void) -> u32;
}
impl DimensionFields {
    unsafe fn values(&self, media: *mut c_void, axis: Option<u32>) -> Option<(i32, bool, u32)> {
        // SAFETY: adapter fields are null for NULL, otherwise readable in the live encoder.
        unsafe {
            self.kind
                .as_ref()
                .copied()
                .zip(axis)
                .map(|(kind, scaled)| (kind, !media.is_null(), scaled))
        }
    }
    fn log(&self, level: c_int, format: &'static CStr) {
        // SAFETY: the name field is loaded atomically (#8027); a NULL encoder
        // borrows a NULL field, and NULL diagnostics ignore the extra argument.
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
/// Non-null encoders and their media must remain live with readable fields under the original getter's synchronization contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_width(encoder: *const c_void) -> u32 {
    // SAFETY: the adapter borrows addresses from the caller's live encoder, or returns nulls.
    let fields = unsafe { obs_encoder_dimensions_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    let media =
        unsafe { EncoderMedia::of_ptr(encoder) }.map_or(core::ptr::null_mut(), |own| own.media());
    // SAFETY: fields remain readable; the media closure is called only for a present video on the media route.
    unsafe {
        let scaled = EncoderVideoRequest::of_ptr(encoder).map(|request| request.scaled_size().0);
        encoder_dimensions::width(
            fields.values(media, scaled),
            || video_output_get_width(media),
            |level, format| fields.log(level, format),
        )
    }
}
/// # Safety
/// Non-null encoders and their media must remain live with readable fields under the original getter's synchronization contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_height(encoder: *const c_void) -> u32 {
    // SAFETY: the adapter borrows addresses from the caller's live encoder, or returns nulls.
    let fields = unsafe { obs_encoder_dimensions_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    let media =
        unsafe { EncoderMedia::of_ptr(encoder) }.map_or(core::ptr::null_mut(), |own| own.media());
    // SAFETY: fields remain readable; the media closure is called only for a present video on the media route.
    unsafe {
        let scaled = EncoderVideoRequest::of_ptr(encoder).map(|request| request.scaled_size().1);
        encoder_dimensions::height(
            fields.values(media, scaled),
            || video_output_get_height(media),
            |level, format| fields.log(level, format),
        )
    }
}
