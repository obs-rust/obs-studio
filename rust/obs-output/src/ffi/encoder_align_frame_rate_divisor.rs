//! Borrow the live C encoder and preserve its raw-video callback identity.
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_timebase::EncoderTimebase;

type Callback = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn obs_encoder_align_forward(
        media: *mut c_void,
        timestamp: u64,
        callback: Option<Callback>,
        encoder: *mut c_void,
    );
}

/// # Safety
/// A non-null encoder and its media must remain live under the same locking
/// and lifetime rules as the original C alignment operation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_align_frame_rate_divisor_with_callback(
    encoder: *mut c_void,
    start_timestamp: u64,
    callback: Option<Callback>,
) {
    if encoder.is_null() {
        return;
    }
    // SAFETY: the caller's live encoder, or NULL, which was rejected above.
    let media = unsafe { EncoderMedia::of_ptr(encoder) }.and_then(|own| NonNull::new(own.media()));
    let Some(media) = media else {
        return;
    };
    // SAFETY: preserve the C short circuit: only a live encoder with media
    // reaches the divisor.
    let divisor = unsafe { EncoderTimebase::of(NonNull::new_unchecked(encoder)) }.divisor();
    crate::encoder_align_frame_rate_divisor::align(
        Some((Some(media), divisor, (callback, encoder))),
        start_timestamp,
        |media, timestamp, (callback, encoder)| {
            // SAFETY: the C entry adapter supplies the actual static
            // receive_video used by start_raw_video. Pass it through unchanged.
            unsafe {
                obs_encoder_align_forward(media.as_ptr(), timestamp, callback, encoder);
            }
        },
    );
}
