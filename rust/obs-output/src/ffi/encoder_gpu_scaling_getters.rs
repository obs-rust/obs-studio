//! Public ABI; the scale type goes through its owner ([`EncoderVideoRequest`],
//! #7706), and C lends the encoder's name for the diagnostics.
use crate::encoder_gpu_scaling_getters;
use core::ffi::{CStr, c_char, c_int, c_void};
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

#[repr(C)]
pub struct GpuScalingFields {
    pub name: *const *mut c_char,
}

unsafe extern "C" {
    fn obs_encoder_gpu_scaling_getters_fields(encoder: *const c_void) -> GpuScalingFields;
    fn blog(level: c_int, format: *const c_char, ...);
}

impl GpuScalingFields {
    fn log(&self, level: c_int, format: &'static CStr) {
        // SAFETY: the name field is loaded atomically (#8027); a NULL encoder
        // borrows a NULL field, and the null diagnostic ignores the extra vararg.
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

/// The encoder's type and scale type, `None` for NULL.
///
/// # Safety
/// As the getters below.
unsafe fn values(encoder: *const c_void) -> Option<(i32, i32)> {
    // SAFETY: the caller's live encoder, or NULL.
    unsafe { EncoderVideoRequest::of_ptr(encoder) }
        .map(|request| (request.kind(), request.gpu_scale_type()))
}

/// # Safety
/// Non-null encoders must remain live with fields readable under the same
/// synchronization required by the original C getter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_gpu_scaling_enabled(encoder: *mut c_void) -> bool {
    // SAFETY: the C adapter only borrows addresses from the caller's live encoder.
    let fields = unsafe { obs_encoder_gpu_scaling_getters_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    encoder_gpu_scaling_getters::enabled(unsafe { values(encoder) }, |level, format| {
        fields.log(level, format)
    })
}

/// # Safety
/// Non-null encoders must remain live with fields readable under the same
/// synchronization required by the original C getter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_get_scale_type(encoder: *mut c_void) -> c_int {
    // SAFETY: the C adapter only borrows addresses from the caller's live encoder.
    let fields = unsafe { obs_encoder_gpu_scaling_getters_fields(encoder) };
    // SAFETY: the caller's live encoder, or NULL.
    encoder_gpu_scaling_getters::scale_type(unsafe { values(encoder) }, |level, format| {
        fields.log(level, format)
    })
}
