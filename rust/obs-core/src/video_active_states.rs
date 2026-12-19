//! Safe core of `libobs/obs-video-active-states.c.h`: the active-state
//! bookkeeping of `obs-video.c`'s graphics thread.
//!
//! [`update_active_states`] (`update_active_states()`) holds the core's
//! `mixes_mutex` across the whole walk. It reads the mix count once, then for
//! each listed mix in order:
//!
//! 1. reads `raw_was_active`, `gpu_was_active` and `was_active`;
//! 2. atomically loads `raw_active`, then `gpu_encoder_active`;
//! 3. asks [`crate::video_output_step::activation`] what changed;
//! 4. clears base frame data, then raw frame data, then GPU frame data for
//!    each that became active;
//! 5. writes back `gpu_was_active`, then `raw_was_active`, then `was_active`
//!    from the answer.
//!
//! A base clear resets `texture_rendered`, `texture_converted`, the raw frame
//! info deque and `cur_texture`; a raw clear zeroes `textures_copied` and
//! frees the same raw frame info deque again; a GPU clear frees the GPU frame
//! info deque. The list, mix fields, mutex and counters stay with the caller
//! through [`Host`]; the C reference and the Rust shim reach the same steps
//! through `libobs/obs-video-active-states-fields.c.h`.
//!
//! The work is only the C's: the lock is taken once and released on every
//! path (including an empty list), the count is read once, duplicate entries
//! in the list are handled as separate visits, no work runs outside the lock,
//! and no arithmetic can overflow or panic.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::c_long;

use crate::video_output_step::{ActivationInput, activation};

/// The core state `update_active_states()` touches: the mix list, its mutex,
/// and each mix's flags, counters and frame-data buffers.
pub trait Host {
    /// A `struct obs_core_video_mix *`, forwarded back unchanged.
    type Mix: Copy;

    /// `pthread_mutex_lock(&obs->video.mixes_mutex)`.
    fn lock_mixes(&mut self);

    /// `pthread_mutex_unlock(&obs->video.mixes_mutex)`.
    fn unlock_mixes(&mut self);

    /// One read of `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;

    /// One read of `obs->video.mixes.array[index]`, for `index < mix_count()`.
    fn mix_at(&mut self, index: usize) -> Self::Mix;

    /// The mix's `raw_was_active`.
    fn raw_was_active(&mut self, mix: Self::Mix) -> bool;

    /// The mix's `gpu_was_active`.
    fn gpu_was_active(&mut self, mix: Self::Mix) -> bool;

    /// The mix's `was_active`.
    fn was_active(&mut self, mix: Self::Mix) -> bool;

    /// `os_atomic_load_long(&mix->raw_active)`.
    fn raw_active(&mut self, mix: Self::Mix) -> c_long;

    /// `os_atomic_load_long(&mix->gpu_encoder_active)`.
    fn gpu_encoder_active(&mut self, mix: Self::Mix) -> c_long;

    /// `clear_base_frame_data()`: `texture_rendered` stored false atomically,
    /// `texture_converted`, the `vframe_info_buffer` deque freed, and
    /// `cur_texture` zeroed.
    fn clear_base_frame_data(&mut self, mix: Self::Mix);

    /// `clear_raw_frame_data()`: `textures_copied` zeroed and the
    /// `vframe_info_buffer` deque freed (again when base was also cleared).
    fn clear_raw_frame_data(&mut self, mix: Self::Mix);

    /// `clear_gpu_frame_data()`: the `vframe_info_buffer_gpu` deque freed.
    fn clear_gpu_frame_data(&mut self, mix: Self::Mix);

    /// Stores the mix's new `gpu_was_active`.
    fn set_gpu_was_active(&mut self, mix: Self::Mix, active: bool);

    /// Stores the mix's new `raw_was_active`.
    fn set_raw_was_active(&mut self, mix: Self::Mix, active: bool);

    /// Stores the mix's new `was_active`.
    fn set_was_active(&mut self, mix: Self::Mix, active: bool);
}

/// `update_active_states()`: update every listed video mix's activity flags
/// and clear the frame data of each output or GPU encoder that became active.
pub fn update_active_states<H: Host>(host: &mut H) {
    host.lock_mixes();
    let count = host.mix_count();
    for index in 0..count {
        let mix = host.mix_at(index);
        let input = ActivationInput {
            raw_was_active: host.raw_was_active(mix),
            gpu_was_active: host.gpu_was_active(mix),
            was_active: host.was_active(mix),
            raw_active: host.raw_active(mix),
            gpu_encoder_active: host.gpu_encoder_active(mix),
        };
        let step = activation(&input);
        if step.clear_base {
            host.clear_base_frame_data(mix);
        }
        if step.clear_raw {
            host.clear_raw_frame_data(mix);
        }
        if step.clear_gpu {
            host.clear_gpu_frame_data(mix);
        }
        host.set_gpu_was_active(mix, step.gpu_active);
        host.set_raw_was_active(mix, step.raw_active);
        host.set_was_active(mix, step.active);
    }
    host.unlock_mixes();
}
