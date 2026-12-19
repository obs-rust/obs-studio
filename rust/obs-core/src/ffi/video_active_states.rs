//! `obs_video_active_states_update()` over C-owned state: the core's mix
//! list, its mutex, and each mix's activity flags, atomic counters and
//! frame-data buffers, behind the private adapters of
//! `libobs/obs-video-active-states-fields.c.h`. The order of the lock, the
//! reads, the clears, the write-backs and the unlock is the safe core's
//! ([`crate::video_active_states::update_active_states`]).
use core::ffi::{c_long, c_void};

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;

unsafe extern "C" {
    fn obs_video_active_states_lock();
    fn obs_video_active_states_unlock();
    fn obs_video_active_states_count() -> usize;
    fn obs_video_active_states_at(index: usize) -> *mut Mix;
    fn obs_video_active_states_raw_was_active(mix: *const Mix) -> bool;
    fn obs_video_active_states_gpu_was_active(mix: *const Mix) -> bool;
    fn obs_video_active_states_was_active(mix: *const Mix) -> bool;
    fn obs_video_active_states_raw_active(mix: *const Mix) -> c_long;
    fn obs_video_active_states_gpu_encoder_active(mix: *const Mix) -> c_long;
    fn obs_video_active_states_clear_base_frame_data(mix: *mut Mix);
    fn obs_video_active_states_clear_raw_frame_data(mix: *mut Mix);
    fn obs_video_active_states_clear_gpu_frame_data(mix: *mut Mix);
    fn obs_video_active_states_set_gpu_was_active(mix: *mut Mix, active: bool);
    fn obs_video_active_states_set_raw_was_active(mix: *mut Mix, active: bool);
    fn obs_video_active_states_set_was_active(mix: *mut Mix, active: bool);
}

struct Seam;

impl crate::video_active_states::Host for Seam {
    type Mix = *mut Mix;

    fn lock_mixes(&mut self) {
        // SAFETY: the live core's mixes_mutex, not held by this thread (the
        // core locks once and unlocks once).
        unsafe { obs_video_active_states_lock() }
    }

    fn unlock_mixes(&mut self) {
        // SAFETY: called once, after `lock`.
        unsafe { obs_video_active_states_unlock() }
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: read under mixes_mutex, which `lock` holds.
        unsafe { obs_video_active_states_count() }
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        // SAFETY: `index < mix_count()` under the same hold of mixes_mutex.
        unsafe { obs_video_active_states_at(index) }
    }

    fn raw_was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: a listed mix is live while mixes_mutex is held.
        unsafe { obs_video_active_states_raw_was_active(mix) }
    }

    fn gpu_was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_gpu_was_active(mix) }
    }

    fn was_active(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_was_active(mix) }
    }

    fn raw_active(&mut self, mix: Self::Mix) -> c_long {
        // SAFETY: as in `raw_was_active`; the adapter loads the count
        // atomically, as the original did.
        unsafe { obs_video_active_states_raw_active(mix) }
    }

    fn gpu_encoder_active(&mut self, mix: Self::Mix) -> c_long {
        // SAFETY: as in `raw_was_active`; the adapter loads the count
        // atomically, as the original did.
        unsafe { obs_video_active_states_gpu_encoder_active(mix) }
    }

    fn clear_base_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_clear_base_frame_data(mix) }
    }

    fn clear_raw_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_clear_raw_frame_data(mix) }
    }

    fn clear_gpu_frame_data(&mut self, mix: Self::Mix) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_clear_gpu_frame_data(mix) }
    }

    fn set_gpu_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_set_gpu_was_active(mix, active) }
    }

    fn set_raw_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_set_raw_was_active(mix, active) }
    }

    fn set_was_active(&mut self, mix: Self::Mix, active: bool) {
        // SAFETY: as in `raw_was_active`.
        unsafe { obs_video_active_states_set_was_active(mix, active) }
    }
}

/// `void update_active_states(void)`: update every listed video mix's
/// activity flags and clear the frame data of each output or GPU encoder
/// that became active.
///
/// # Safety
/// As for the C function: the core is initialized, its `mixes_mutex` is not
/// held by this thread, and every listed mix is live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_active_states_update() {
    crate::video_active_states::update_active_states(&mut Seam)
}
