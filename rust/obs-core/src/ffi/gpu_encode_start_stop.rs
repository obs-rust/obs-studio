//! `start_gpu_encode()` / `stop_gpu_encode()` (#6432). The order of the
//! steps is the safe core's ([`crate::gpu_encode_start_stop`]); the mix
//! lookup is obs-core's own `get_mix_for_video()`, named through
//! [`GpuEncodeCalls`], and every other step one private adapter of
//! `libobs/obs-gpu-encode-start-stop-fields.c.h`. The Tier 3 probe runs the
//! same shim bodies over a recording lookup, with the adapters compiled over
//! the oracle's recording stand-ins.
use core::ffi::c_void;
use core::ptr::NonNull;

use crate::ffi::encoder_media::EncoderMedia;
use crate::gpu_encode_start_stop::{GpuEncode, start, stop};

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;
/// `obs_encoder_t`, opaque here.
pub type Encoder = c_void;
/// `video_t`, opaque here.
pub type Video = c_void;

unsafe extern "C" {
    fn obs_gpu_encode_pin(mix: *mut Mix);
    fn obs_gpu_encode_unpin(mix: *mut Mix);
    fn obs_gpu_encode_lifecycle_lock(mix: *mut Mix);
    fn obs_gpu_encode_lifecycle_unlock(mix: *mut Mix);
    fn obs_gpu_encode_tearing_down(mix: *mut Mix) -> bool;
    fn obs_gpu_encode_set_tearing_down(mix: *mut Mix, tearing_down: bool);
    fn obs_gpu_encode_teardown_wait(mix: *mut Mix) -> bool;
    fn obs_gpu_encode_teardown_broadcast(mix: *mut Mix) -> bool;
    fn obs_gpu_encode_log_wait_failed();
    fn obs_gpu_encode_log_broadcast_failed();
    fn obs_gpu_encode_enter_graphics();
    fn obs_gpu_encode_leave_graphics();
    fn obs_gpu_encode_encoders_lock(mix: *mut Mix);
    fn obs_gpu_encode_encoders_unlock(mix: *mut Mix);
    fn obs_gpu_encode_encoder_count(mix: *mut Mix) -> usize;
    fn obs_gpu_encode_push_encoder(mix: *mut Mix, encoder: *mut Encoder);
    fn obs_gpu_encode_erase_encoder(mix: *mut Mix, encoder: *mut Encoder);
    fn obs_gpu_encode_init_pool(mix: *mut Mix) -> bool;
    fn obs_gpu_encode_free_pool(mix: *mut Mix);
    fn obs_gpu_encode_stop_thread(mix: *mut Mix);
    fn obs_gpu_encode_textures_inc(mix: *mut Mix);
    fn obs_gpu_encode_textures_dec(mix: *mut Mix);
    fn obs_gpu_encode_wait_inactive(mix: *mut Mix);
    fn obs_gpu_encode_add_waiter(mix: *mut Mix);
    fn obs_gpu_encode_remove_waiter(mix: *mut Mix) -> bool;
    fn obs_gpu_encode_has_waiters(mix: *mut Mix) -> bool;
}

/// The lookup `start_gpu_encode()` and `stop_gpu_encode()` make.
pub trait GpuEncodeCalls {
    /// `get_mix_for_video(video)`.
    ///
    /// # Safety
    /// As for `get_mix_for_video()`: an initialized core.
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix;
}

/// The production lookup.
struct Libobs;

impl GpuEncodeCalls for Libobs {
    unsafe fn get_mix(&mut self, video: *mut Video) -> *mut Mix {
        // SAFETY: the caller's contract: an initialized core.
        unsafe { super::get_mix_for_video::get_mix_for_video(video) }
    }
}

/// One call's encoder and lookup. Every step below is one adapter call on
/// the mix the lookup returned; the original's contract (a live encoder, a
/// live mix for a stop, the mix's locks, condition, event and pool set up)
/// is the caller's, as for the C functions.
struct Call<'a, C> {
    calls: &'a mut C,
    encoder: *mut Encoder,
}

impl<C: GpuEncodeCalls> GpuEncode for Call<'_, C> {
    type Mix = *mut Mix;
    fn mix(&mut self) -> *mut Mix {
        // SAFETY: the caller's live encoder and initialized core.
        unsafe {
            let encoder = NonNull::new_unchecked(self.encoder.cast());
            self.calls.get_mix(EncoderMedia::of(encoder).media().cast())
        }
    }
    fn found(&self, mix: *mut Mix) -> bool {
        !mix.is_null()
    }
    fn pin(&mut self, mix: *mut Mix) {
        // SAFETY: the looked-up mix, under the caller's contract.
        unsafe { obs_gpu_encode_pin(mix) }
    }
    fn unpin(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_unpin(mix) }
    }
    fn lock_lifecycle(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_lifecycle_lock(mix) }
    }
    fn unlock_lifecycle(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; locked by this call.
        unsafe { obs_gpu_encode_lifecycle_unlock(mix) }
    }
    fn tearing_down(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`; read under the lifecycle mutex.
        unsafe { obs_gpu_encode_tearing_down(mix) }
    }
    fn set_tearing_down(&mut self, mix: *mut Mix, tearing_down: bool) {
        // SAFETY: as in `pin`; written under the lifecycle mutex.
        unsafe { obs_gpu_encode_set_tearing_down(mix, tearing_down) }
    }
    fn wait_teardown(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`; the lifecycle mutex is held.
        unsafe { obs_gpu_encode_teardown_wait(mix) }
    }
    fn wake_starts(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_teardown_broadcast(mix) }
    }
    fn log_wait_failed(&mut self) {
        // SAFETY: a fixed message.
        unsafe { obs_gpu_encode_log_wait_failed() }
    }
    fn log_wake_failed(&mut self) {
        // SAFETY: a fixed message.
        unsafe { obs_gpu_encode_log_broadcast_failed() }
    }
    fn enter_graphics(&mut self) {
        // SAFETY: the caller's initialized core.
        unsafe { obs_gpu_encode_enter_graphics() }
    }
    fn leave_graphics(&mut self) {
        // SAFETY: entered by this call.
        unsafe { obs_gpu_encode_leave_graphics() }
    }
    fn lock_encoders(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_encoders_lock(mix) }
    }
    fn unlock_encoders(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; locked by this call.
        unsafe { obs_gpu_encode_encoders_unlock(mix) }
    }
    fn encoder_count(&mut self, mix: *mut Mix) -> usize {
        // SAFETY: as in `pin`; read under `gpu_encoder_mutex`.
        unsafe { obs_gpu_encode_encoder_count(mix) }
    }
    fn push_encoder(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; under `gpu_encoder_mutex`.
        unsafe { obs_gpu_encode_push_encoder(mix, self.encoder) }
    }
    fn erase_encoder(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; under `gpu_encoder_mutex`.
        unsafe { obs_gpu_encode_erase_encoder(mix, self.encoder) }
    }
    fn init_pool(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`; under graphics and `gpu_encoder_mutex`.
        unsafe { obs_gpu_encode_init_pool(mix) }
    }
    fn free_pool(&mut self, mix: *mut Mix) {
        // SAFETY: as in `init_pool`.
        unsafe { obs_gpu_encode_free_pool(mix) }
    }
    fn stop_pool_thread(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; this stop owns the teardown.
        unsafe { obs_gpu_encode_stop_thread(mix) }
    }
    fn raise_textures(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_textures_inc(mix) }
    }
    fn lower_textures(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`.
        unsafe { obs_gpu_encode_textures_dec(mix) }
    }
    fn wait_inactive(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; no mutex held.
        unsafe { obs_gpu_encode_wait_inactive(mix) }
    }
    fn add_waiter(&mut self, mix: *mut Mix) {
        // SAFETY: as in `pin`; under the lifecycle mutex.
        unsafe { obs_gpu_encode_add_waiter(mix) }
    }
    fn remove_waiter(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`; under the lifecycle mutex.
        unsafe { obs_gpu_encode_remove_waiter(mix) }
    }
    fn has_waiters(&mut self, mix: *mut Mix) -> bool {
        // SAFETY: as in `pin`; under the lifecycle mutex.
        unsafe { obs_gpu_encode_has_waiters(mix) }
    }
}

/// `start_gpu_encode()` over the given lookup.
///
/// # Safety
/// As for the C function: an initialized core and a live encoder; a found
/// mix has its locks, condition and pool state set up.
pub unsafe fn start_gpu_encode_with<C: GpuEncodeCalls>(
    calls: &mut C,
    encoder: *mut Encoder,
) -> bool {
    start(&mut Call { calls, encoder })
}

/// `stop_gpu_encode()` over the given lookup.
///
/// # Safety
/// As for the C function: an initialized core and a live encoder whose mix
/// is found and set up (the original never checks it).
pub unsafe fn stop_gpu_encode_with<C: GpuEncodeCalls>(calls: &mut C, encoder: *mut Encoder) {
    stop(&mut Call { calls, encoder });
}

/// # Safety
/// As for the C function: an initialized core and a live encoder; a found
/// mix has its locks, condition and pool state set up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn start_gpu_encode(encoder: *mut Encoder) -> bool {
    // SAFETY: the caller's contract, passed through.
    unsafe { start_gpu_encode_with(&mut Libobs, encoder) }
}

/// # Safety
/// As for the C function: an initialized core and a live encoder whose mix
/// is found and set up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stop_gpu_encode(encoder: *mut Encoder) {
    // SAFETY: the caller's contract, passed through.
    unsafe { stop_gpu_encode_with(&mut Libobs, encoder) }
}
