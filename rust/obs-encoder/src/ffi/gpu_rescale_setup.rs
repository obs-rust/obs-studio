//! `obs_encoder_set_up_gpu_rescale()` (hidden, #7077), the original static
//! `maybe_set_up_gpu_rescale()`, over the live adapter
//! `libobs/obs-encoder-gpu-rescale-setup-fields.c.h`, which keeps the GPU
//! rescale decisions, `get_mix_for_video()`, the mixes mutex, the mix list
//! and fields, the mix creation and free and `obs_encoder_set_video()` in C. What
//! the encoder asks for goes through its owner ([`EncoderVideoRequest`], #7706).
use crate::gpu_rescale_setup::{Encoder, Output, set_up};
use ::core::ffi::{c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

/// `struct obs_encoder_gpu_rescale_request` of `obs-encoder-gpu-rescale.h`.
#[repr(C)]
struct Request {
    scale_type: c_int,
    scaled_width: u32,
    scaled_height: u32,
    format: c_int,
    colorspace: c_int,
    range: c_int,
}

unsafe extern "C" {
    fn obs_encoder_gpu_rescale_setup_wanted(video: *const c_void, request: *const Request) -> bool;
    fn obs_encoder_gpu_rescale_setup_target(
        video: *const c_void,
        request: *const Request,
        target: *mut Output,
    );
    fn obs_encoder_gpu_rescale_setup_current_mix(video: *mut c_void) -> *mut c_void;
    fn obs_encoder_gpu_rescale_setup_encoder_only(mix: *const c_void) -> bool;
    fn obs_encoder_gpu_rescale_setup_lock_mixes();
    fn obs_encoder_gpu_rescale_setup_mix_count() -> usize;
    fn obs_encoder_gpu_rescale_setup_matches(
        scale_type: c_int,
        idx: usize,
        current_mix: *const c_void,
        target: *const Output,
    ) -> bool;
    fn obs_encoder_gpu_rescale_setup_use_mix(encoder: *mut c_void, idx: usize);
    fn obs_encoder_gpu_rescale_setup_unlock_mixes();
    fn obs_encoder_gpu_rescale_setup_create_mix(
        scale_type: c_int,
        current_mix: *const c_void,
        target: *const Output,
    ) -> *mut c_void;
    fn obs_encoder_gpu_rescale_setup_claim_mix(mix: *mut c_void, current_mix: *const c_void);
    fn obs_encoder_gpu_rescale_setup_free_mix(mix: *mut c_void);
    fn obs_encoder_gpu_rescale_setup_add_mix(mix: *mut c_void);
    fn obs_encoder_gpu_rescale_setup_use_new_mix(encoder: *mut c_void, mix: *const c_void);
}

/// The caller's live encoder, as the C requires (the original dereferences
/// it at once).
struct Live(*mut c_void);

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.0)) }
    }

    fn video_request(&self) -> EncoderVideoRequest {
        // SAFETY: the caller's live encoder, never NULL, which nobody configures
        // while it is set up.
        unsafe { EncoderVideoRequest::of(NonNull::new_unchecked(self.0)) }
    }
    fn request(&self) -> Request {
        let request = self.video_request();
        let (scaled_width, scaled_height) = request.scaled_size();
        Request {
            scale_type: request.gpu_scale_type(),
            scaled_width,
            scaled_height,
            format: request.format().cast_signed(),
            colorspace: request.color_space().cast_signed(),
            range: request.range().cast_signed(),
        }
    }
}

// SAFETY (every method below): the pointer is the caller's live encoder,
// which stays alive for the call. A mix is one `get_mix_for_video()` or
// `obs_create_video_mix()` returned: the current mix stays in the core's
// list for the call (only the encoder holding it could free it), and the new
// one is the setup's own until it is added or freed. Mix indexes are below
// the length the core has just read under the mixes mutex, which it holds
// from `lock_mixes()` to `unlock_mixes()`.
impl Encoder for Live {
    type Mix = NonNull<c_void>;

    fn wanted(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_gpu_rescale_setup_wanted(self.media_owner().media(), &self.request()) }
    }
    fn target(&mut self) -> Output {
        let mut target = Output::default();
        // SAFETY: see the impl; wanted() found the media the adapter reads.
        unsafe {
            obs_encoder_gpu_rescale_setup_target(
                self.media_owner().media(),
                &self.request(),
                &mut target,
            )
        };
        target
    }
    fn current_mix(&mut self) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe {
            obs_encoder_gpu_rescale_setup_current_mix(self.media_owner().media())
        })
    }
    fn encoder_only(&mut self, mix: NonNull<c_void>) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_gpu_rescale_setup_encoder_only(mix.as_ptr()) }
    }
    fn store_original_video(&mut self) {
        let own = self.media_owner();
        own.set_original_video(own.media());
    }
    fn lock_mixes(&mut self) {
        // SAFETY: the core's mixes mutex, initialized with the core.
        unsafe { obs_encoder_gpu_rescale_setup_lock_mixes() }
    }
    fn mix_count(&mut self) -> usize {
        // SAFETY: see the impl; lock_mixes() took the mutex.
        unsafe { obs_encoder_gpu_rescale_setup_mix_count() }
    }
    fn matches(&mut self, idx: usize, current: NonNull<c_void>, target: &Output) -> bool {
        // SAFETY: see the impl; idx is below mix_count().
        unsafe {
            obs_encoder_gpu_rescale_setup_matches(
                self.video_request().gpu_scale_type(),
                idx,
                current.as_ptr(),
                target,
            )
        }
    }
    fn use_mix(&mut self, idx: usize) {
        // SAFETY: see the impl; idx is below mix_count().
        unsafe { obs_encoder_gpu_rescale_setup_use_mix(self.0, idx) }
    }
    fn unlock_mixes(&mut self) {
        // SAFETY: lock_mixes() took the mutex.
        unsafe { obs_encoder_gpu_rescale_setup_unlock_mixes() }
    }
    fn create_mix(&mut self, current: NonNull<c_void>, target: &Output) -> Option<NonNull<c_void>> {
        // SAFETY: see the impl.
        NonNull::new(unsafe {
            obs_encoder_gpu_rescale_setup_create_mix(
                self.video_request().gpu_scale_type(),
                current.as_ptr(),
                target,
            )
        })
    }
    fn claim_mix(&mut self, mix: NonNull<c_void>, current: NonNull<c_void>) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_gpu_rescale_setup_claim_mix(mix.as_ptr(), current.as_ptr()) }
    }
    fn free_mix(&mut self, mix: NonNull<c_void>) {
        // SAFETY: see the impl; the new mix was never added, so nothing else
        // holds it.
        unsafe { obs_encoder_gpu_rescale_setup_free_mix(mix.as_ptr()) }
    }
    fn add_mix(&mut self, mix: NonNull<c_void>) {
        // SAFETY: see the impl; the mutex is held.
        unsafe { obs_encoder_gpu_rescale_setup_add_mix(mix.as_ptr()) }
    }
    fn use_new_mix(&mut self, mix: NonNull<c_void>) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_gpu_rescale_setup_use_new_mix(self.0, mix.as_ptr()) }
    }
}

/// `static void maybe_set_up_gpu_rescale(struct obs_encoder *encoder)`,
/// under a hidden name.
///
/// # Safety
/// The encoder is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_up_gpu_rescale(encoder: *mut c_void) {
    set_up(&mut Live(encoder));
}
