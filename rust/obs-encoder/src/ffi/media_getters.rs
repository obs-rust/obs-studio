//! Read the real private layout only after rejecting a NULL encoder. The frame rate
//! override and the media go through their owners ([`EncoderFpsOverride`] and
//! [`EncoderMedia`], #7706).
use crate::media_getters::{Getter, Media, get};
use core::ffi::{c_char, c_int, c_void};
use core::ptr::NonNull;
use obs_core::ffi::encoder_fps_override::EncoderFpsOverride;
use obs_core::ffi::encoder_media::EncoderMedia;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fields {
    pub encoder_type: c_int,
    pub name: *const c_char,
}

unsafe extern "C" {
    fn obs_encoder_media_getters_fields(encoder: *const c_void) -> Fields;
    fn blog(level: c_int, format: *const c_char, ...);
}

unsafe fn select(encoder: *const c_void, getter: Getter) -> *mut c_void {
    let fields = if encoder.is_null() {
        None
    } else {
        // SAFETY: the public API requires a live encoder; NULL was rejected above.
        Some(unsafe { obs_encoder_media_getters_fields(encoder) })
    };
    // SAFETY: the same live encoder, which is only read.
    let fps_override = NonNull::new(encoder.cast_mut())
        .and_then(|encoder| unsafe { EncoderFpsOverride::of(encoder) }.get());
    // SAFETY: the live encoder, or NULL.
    let parent = unsafe { EncoderMedia::of_ptr(encoder) }.and_then(|own| NonNull::new(own.media()));
    let media = fields.map(|fields| Media {
        encoder_type: fields.encoder_type,
        parent: parent.map(NonNull::as_ptr),
        fps_override: fps_override.map(NonNull::as_ptr),
    });
    get(media, getter, |level, format| {
        // SAFETY: static format has at most one %s, matching the borrowed name.
        // NULL diagnostics have no substitutions and do not inspect the name.
        unsafe {
            blog(
                level,
                format.as_ptr(),
                fields.map_or(core::ptr::null(), |f| f.name),
            )
        }
    })
    .unwrap_or(core::ptr::null_mut())
}

/// # Safety
/// A non-NULL encoder must be live and readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_video(encoder: *const c_void) -> *mut c_void {
    // SAFETY: forwards the public API's live encoder precondition.
    unsafe { select(encoder, Getter::Video) }
}

/// # Safety
/// A non-NULL encoder must be live and readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_parent_video(encoder: *const c_void) -> *mut c_void {
    // SAFETY: forwards the public API's live encoder precondition.
    unsafe { select(encoder, Getter::ParentVideo) }
}

/// # Safety
/// A non-NULL encoder must be live and readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_audio(encoder: *const c_void) -> *mut c_void {
    // SAFETY: forwards the public API's live encoder precondition.
    unsafe { select(encoder, Getter::Audio) }
}
