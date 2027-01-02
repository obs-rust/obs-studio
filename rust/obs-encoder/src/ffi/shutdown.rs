//! `obs_encoder_shutdown()` (hidden, #6274) over the live adapter
//! `libobs/obs-encoder-shutdown-fields.c.h`, which keeps the mixes
//! mutex, the plugin's destroy, the timing fields, the GPU rescale
//! decisions, the mix release and free, the paired encoders' weak releases
//! and the last error in C.
//! The init mutex goes through its guard ([`EncoderInitLock`], #7706).
use crate::shutdown::{Encoder, MixStep, shutdown};
use ::core::ffi::{c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_frames::EncoderFrames;
use obs_core::ffi::encoder_init_lock::EncoderInitLock;
use obs_core::ffi::encoder_loop_state::EncoderLoopState;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_timing::EncoderTiming;

unsafe extern "C" {
    fn obs_encoder_shutdown_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_entry_plugin_destroy(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_clear_data(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_lock_mixes();
    fn obs_encoder_shutdown_entry_mix_count() -> usize;
    fn obs_encoder_shutdown_entry_mix_step(video: *const c_void, idx: usize) -> c_int;
    fn obs_encoder_shutdown_entry_restore_original_video(encoder: *mut c_void, video: *mut c_void);
    fn obs_encoder_shutdown_entry_release_mix_ref(idx: usize) -> bool;
    fn obs_encoder_shutdown_entry_erase_mix(idx: usize);
    fn obs_encoder_shutdown_entry_unlock_mixes();
    fn obs_encoder_shutdown_entry_release_paired(paired: *mut c_void);
    fn obs_encoder_shutdown_entry_clear_last_error(encoder: *mut c_void);
}

/// `OBS_ENCODER_GPU_RESCALE_RELEASE_STOP` of `obs-encoder-gpu-rescale.h`.
const RELEASE_STOP: c_int = 1;
/// `OBS_ENCODER_GPU_RESCALE_RELEASE_DROP`.
const RELEASE_DROP: c_int = 2;

/// The caller's live encoder, as the C requires (the original dereferences
/// it at once).
struct Live {
    encoder: *mut c_void,
    /// The init mutex, while the core holds it.
    init: Option<EncoderInitLock>,
}

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's pairing and start times.
    #[inline]
    fn timing(&self) -> EncoderTiming {
        // SAFETY: the caller's live encoder, never NULL. The core asks under the init
        // mutex, and a shutdown has no connection.
        unsafe { EncoderTiming::of(NonNull::new_unchecked(self.encoder)) }
    }
}

// SAFETY (every method below): the pointer is the caller's live encoder,
// which stays alive for the call. Mix indexes are below the length the core
// has just read under the mixes mutex, which it holds from `lock_mixes()` to
// `unlock_mixes()`; paired indexes are below the length it has just read
// under the init mutex, held from `lock_init()` to `unlock_init()`.
impl Encoder for Live {
    fn lock_init(&mut self) {
        // SAFETY: see the impl; the encoder outlives the value, which unlock_init() drops.
        self.init =
            NonNull::new(self.encoder).map(|encoder| unsafe { EncoderInitLock::lock(encoder) });
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_has_data(self.encoder) }
    }
    fn plugin_destroy(&mut self) {
        // SAFETY: see the impl; has_data() found the plugin's data, so the
        // type is registered and has a destroy.
        unsafe { obs_encoder_shutdown_entry_plugin_destroy(self.encoder) }
    }
    fn clear_data(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_clear_data(self.encoder) }
    }
    fn reset_timing(&mut self) {
        // SAFETY: see the impl; a shutdown has no encode thread.
        let state = unsafe { EncoderLoopState::of(NonNull::new_unchecked(self.encoder)) };
        state.set_divisor_counter(0);
        state.set_gpu_encode_failed(false);
        // SAFETY: see the impl; under the init mutex, without a connection.
        unsafe { EncoderFrames::of(NonNull::new_unchecked(self.encoder)) }.set_offset_usec(0);
        self.timing().reset();
    }
    fn lock_mixes(&mut self) {
        // SAFETY: the core's mixes mutex, initialized with the core.
        unsafe { obs_encoder_shutdown_entry_lock_mixes() }
    }
    fn mix_count(&mut self) -> usize {
        // SAFETY: see the impl; lock_mixes() took the mutex.
        unsafe { obs_encoder_shutdown_entry_mix_count() }
    }
    fn mix_step(&mut self, idx: usize) -> MixStep {
        // SAFETY: see the impl; idx is below mix_count().
        match unsafe { obs_encoder_shutdown_entry_mix_step(self.media_owner().media(), idx) } {
            RELEASE_STOP => MixStep::Stop,
            RELEASE_DROP => MixStep::Drop,
            _ => MixStep::Skip,
        }
    }
    fn restore_original_video(&mut self) {
        let video = self.media_owner().original_video();
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_restore_original_video(self.encoder, video) }
    }
    fn release_mix_ref(&mut self, idx: usize) -> bool {
        // SAFETY: see the impl; idx is below mix_count().
        unsafe { obs_encoder_shutdown_entry_release_mix_ref(idx) }
    }
    fn erase_mix(&mut self, idx: usize) {
        // SAFETY: see the impl; idx is below mix_count() and nothing changed
        // the list since.
        unsafe { obs_encoder_shutdown_entry_erase_mix(idx) }
    }
    fn unlock_mixes(&mut self) {
        // SAFETY: lock_mixes() took the mutex.
        unsafe { obs_encoder_shutdown_entry_unlock_mixes() }
    }
    fn paired_count(&mut self) -> usize {
        self.timing().paired_count()
    }
    fn release_paired(&mut self, idx: usize) {
        if let Some(paired) = self.timing().paired(idx) {
            // SAFETY: the list's own weak reference, released once.
            unsafe { obs_encoder_shutdown_entry_release_paired(paired.as_ptr()) }
        }
    }
    fn free_paired(&mut self) {
        // SAFETY: under the init mutex, without a connection.
        unsafe { self.timing().free_paired() }
    }
    fn clear_last_error(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_clear_last_error(self.encoder) }
    }
    fn unlock_init(&mut self) {
        self.init = None;
    }
}

/// `void obs_encoder_shutdown(obs_encoder_t *encoder)`.
///
/// # Safety
/// The encoder is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_shutdown(encoder: *mut c_void) {
    shutdown(&mut Live {
        encoder,
        init: None,
    });
}
