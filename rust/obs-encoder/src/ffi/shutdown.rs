//! `obs_encoder_shutdown()` (hidden, #6274) over the live adapter
//! `libobs/obs-encoder-shutdown-fields.c.h`, which keeps the init and mixes
//! mutexes, the plugin's destroy, the timing fields, the GPU rescale
//! decisions, the mix release and free, the paired encoders' weak releases
//! and the last error in C.
use crate::shutdown::{Encoder, MixStep, shutdown};
use ::core::ffi::{c_int, c_void};
use ::core::sync::atomic::{AtomicU64, Ordering};

unsafe extern "C" {
    fn obs_encoder_shutdown_entry_lock_init(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_has_data(encoder: *const c_void) -> bool;
    fn obs_encoder_shutdown_entry_plugin_destroy(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_clear_data(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_reset_timing(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_start_ts(encoder: *mut c_void) -> *mut u64;
    fn obs_encoder_shutdown_entry_lock_mixes();
    fn obs_encoder_shutdown_entry_mix_count() -> usize;
    fn obs_encoder_shutdown_entry_mix_step(encoder: *const c_void, idx: usize) -> c_int;
    fn obs_encoder_shutdown_entry_restore_original_video(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_release_mix_ref(idx: usize) -> bool;
    fn obs_encoder_shutdown_entry_erase_mix(idx: usize);
    fn obs_encoder_shutdown_entry_unlock_mixes();
    fn obs_encoder_shutdown_entry_paired_count(encoder: *const c_void) -> usize;
    fn obs_encoder_shutdown_entry_release_paired(encoder: *mut c_void, idx: usize);
    fn obs_encoder_shutdown_entry_free_paired(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_clear_last_error(encoder: *mut c_void);
    fn obs_encoder_shutdown_entry_unlock_init(encoder: *mut c_void);
}

/// `OBS_ENCODER_GPU_RESCALE_RELEASE_STOP` of `obs-encoder-gpu-rescale.h`.
const RELEASE_STOP: c_int = 1;
/// `OBS_ENCODER_GPU_RESCALE_RELEASE_DROP`.
const RELEASE_DROP: c_int = 2;

/// The caller's live encoder, as the C requires (the original dereferences
/// it at once).
struct Live(*mut c_void);

// SAFETY (every method below): the pointer is the caller's live encoder,
// which stays alive for the call. Mix indexes are below the length the core
// has just read under the mixes mutex, which it holds from `lock_mixes()` to
// `unlock_mixes()`; paired indexes are below the length it has just read
// under the init mutex, held from `lock_init()` to `unlock_init()`.
impl Encoder for Live {
    fn lock_init(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_lock_init(self.0) }
    }
    fn has_data(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_has_data(self.0) }
    }
    fn plugin_destroy(&mut self) {
        // SAFETY: see the impl; has_data() found the plugin's data, so the
        // type is registered and has a destroy.
        unsafe { obs_encoder_shutdown_entry_plugin_destroy(self.0) }
    }
    fn clear_data(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_clear_data(self.0) }
    }
    fn reset_timing(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_reset_timing(self.0) };
        // `start_ts` last, after `start_ts_set` is cleared, and atomically:
        // a paired audio encoder's thread can be loading it (#7094).
        // SAFETY: the live encoder's own aligned `uint64_t` field; every
        // access that can race with this one is atomic.
        unsafe { AtomicU64::from_ptr(obs_encoder_shutdown_entry_start_ts(self.0)) }
            .store(0, Ordering::SeqCst);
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
        match unsafe { obs_encoder_shutdown_entry_mix_step(self.0, idx) } {
            RELEASE_STOP => MixStep::Stop,
            RELEASE_DROP => MixStep::Drop,
            _ => MixStep::Skip,
        }
    }
    fn restore_original_video(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_restore_original_video(self.0) }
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
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_paired_count(self.0) }
    }
    fn release_paired(&mut self, idx: usize) {
        // SAFETY: see the impl; idx is below paired_count().
        unsafe { obs_encoder_shutdown_entry_release_paired(self.0, idx) }
    }
    fn free_paired(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_free_paired(self.0) }
    }
    fn clear_last_error(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_shutdown_entry_clear_last_error(self.0) }
    }
    fn unlock_init(&mut self) {
        // SAFETY: see the impl; lock_init() took the mutex.
        unsafe { obs_encoder_shutdown_entry_unlock_init(self.0) }
    }
}

/// `void obs_encoder_shutdown(obs_encoder_t *encoder)`.
///
/// # Safety
/// The encoder is live, as the C requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_shutdown(encoder: *mut c_void) {
    shutdown(&mut Live(encoder));
}
