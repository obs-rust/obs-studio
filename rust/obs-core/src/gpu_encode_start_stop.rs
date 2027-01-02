//! Safe core of `libobs/obs-gpu-encode-start-stop.c.h`: `start_gpu_encode()`
//! and `stop_gpu_encode()` (#6432), which add an encoder to, or remove it
//! from, its mix's GPU encoders, creating the GPU encoding pool for the first
//! one and tearing it down after the last.
//!
//! Start: the mix is looked up (none: false, nothing else); it is pinned
//! (`gpu_encoder_active` up); under the lifecycle mutex a running teardown is
//! waited out (a failed wait logs, unlocks, unpins and fails); then graphics,
//! then `gpu_encoder_mutex`; the first encoder creates the pool, a failed
//! creation frees it, a success adds the encoder; after both unlocks a
//! success raises the output's texture encoder count; the lifecycle mutex is
//! released and a failure unpins.
//!
//! Stop: the mix is looked up (never checked, as the original never checks
//! it); under the lifecycle mutex a running teardown means another stop owns
//! it, so it returns; under `gpu_encoder_mutex` the encoder is erased, the
//! last one marks the teardown, any other counts itself as a waiter, and the
//! texture encoder count goes down; both mutexes are released before the
//! wait for the pool to go inactive. Any other stop then, under the
//! lifecycle mutex, stops waiting and, when no stop waits any more, wakes
//! the teardown condition (a failed wake logs), and unpins last. The last
//! one waits, under the lifecycle mutex, on the teardown condition until no
//! stop waits (a failed wait logs and ends it), then stops the worker,
//! frees the pool under graphics and `gpu_encoder_mutex`, clears the
//! teardown and wakes waiting starts under the lifecycle mutex (a failed
//! wake logs), and unpins last. Every step itself stays with the host.
//!
//! Fixed in both (#7093, #7191): in the upstream C, a stop that is not the
//! last unpins under `gpu_encoder_mutex` and then waits on
//! `gpu_encode_inactive` with no claim on the pool, so the last stop can
//! free the pool, and destroy that event, first: a wait on a destroyed (or
//! NULL) event, which hung the unchanged `test_gpu_encode_parallel` against
//! the C reference. Here, and in `libobs/obs-gpu-encode-start-stop.c.h`,
//! the last stop frees the pool only once every such stop's wait is over,
//! and those stops keep their pin until then, so the mix they touch after
//! the wait stays too.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What starting or stopping GPU encoding asks of the host, in the
/// original's order. `Mix` is the `struct obs_core_video_mix *`.
pub trait GpuEncode {
    /// A `struct obs_core_video_mix *`, possibly NULL.
    type Mix: Copy;
    /// `get_mix_for_video(encoder->media)`.
    fn mix(&mut self) -> Self::Mix;
    /// Whether the lookup found a mix (`video != NULL`).
    fn found(&self, mix: Self::Mix) -> bool;
    /// `os_atomic_inc_long(&video->gpu_encoder_active)`.
    fn pin(&mut self, mix: Self::Mix);
    /// `os_atomic_dec_long(&video->gpu_encoder_active)`.
    fn unpin(&mut self, mix: Self::Mix);
    /// `pthread_mutex_lock(&video->gpu_encoder_lifecycle_mutex)`.
    fn lock_lifecycle(&mut self, mix: Self::Mix);
    /// `pthread_mutex_unlock(&video->gpu_encoder_lifecycle_mutex)`.
    fn unlock_lifecycle(&mut self, mix: Self::Mix);
    /// `video->gpu_encoder_tearing_down`.
    fn tearing_down(&mut self, mix: Self::Mix) -> bool;
    /// `video->gpu_encoder_tearing_down = tearing_down`.
    fn set_tearing_down(&mut self, mix: Self::Mix, tearing_down: bool);
    /// `pthread_cond_wait(&video->gpu_encoder_teardown_cond,
    /// &video->gpu_encoder_lifecycle_mutex) == 0`.
    fn wait_teardown(&mut self, mix: Self::Mix) -> bool;
    /// `pthread_cond_broadcast(&video->gpu_encoder_teardown_cond) == 0`.
    fn wake_starts(&mut self, mix: Self::Mix) -> bool;
    /// `blog(LOG_ERROR, "Could not wait for GPU encoder teardown")`.
    fn log_wait_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not wake GPU encoder starts after teardown")`.
    fn log_wake_failed(&mut self);
    /// `obs_enter_graphics()`.
    fn enter_graphics(&mut self);
    /// `obs_leave_graphics()`.
    fn leave_graphics(&mut self);
    /// `pthread_mutex_lock(&video->gpu_encoder_mutex)`.
    fn lock_encoders(&mut self, mix: Self::Mix);
    /// `pthread_mutex_unlock(&video->gpu_encoder_mutex)`.
    fn unlock_encoders(&mut self, mix: Self::Mix);
    /// `video->gpu_encoders.num`.
    fn encoder_count(&mut self, mix: Self::Mix) -> usize;
    /// `da_push_back(video->gpu_encoders, &encoder)`.
    fn push_encoder(&mut self, mix: Self::Mix);
    /// `da_erase_item(video->gpu_encoders, &encoder)`.
    fn erase_encoder(&mut self, mix: Self::Mix);
    /// `init_gpu_encoding(video)`.
    fn init_pool(&mut self, mix: Self::Mix) -> bool;
    /// `free_gpu_encoding(video)`.
    fn free_pool(&mut self, mix: Self::Mix);
    /// `stop_gpu_encoding_thread(video)`.
    fn stop_pool_thread(&mut self, mix: Self::Mix);
    /// `video_output_inc_texture_encoders(video->video)`.
    fn raise_textures(&mut self, mix: Self::Mix);
    /// `video_output_dec_texture_encoders(video->video)`.
    fn lower_textures(&mut self, mix: Self::Mix);
    /// `obs_gpu_encode_signal_wait_idle(video->gpu_encode_signal)`.
    fn wait_inactive(&mut self, mix: Self::Mix);
    /// `video->gpu_encoder_stop_waiters++` (#7093).
    fn add_waiter(&mut self, mix: Self::Mix);
    /// `--video->gpu_encoder_stop_waiters == 0` (#7093).
    fn remove_waiter(&mut self, mix: Self::Mix) -> bool;
    /// `video->gpu_encoder_stop_waiters != 0` (#7093).
    fn has_waiters(&mut self, mix: Self::Mix) -> bool;
}

/// `start_gpu_encode()`: whether the encoder was added.
pub fn start<H: GpuEncode>(host: &mut H) -> bool {
    let mix = host.mix();
    if !host.found(mix) {
        return false;
    }

    // Pin the mix through pool creation and any teardown wait.
    host.pin(mix);

    host.lock_lifecycle(mix);
    while host.tearing_down(mix) {
        if !host.wait_teardown(mix) {
            host.log_wait_failed();
            host.unlock_lifecycle(mix);
            host.unpin(mix);
            return false;
        }
    }

    // Lock order: lifecycle -> graphics -> gpu_encoder_mutex.
    host.enter_graphics();
    host.lock_encoders(mix);

    let success = host.encoder_count(mix) != 0 || host.init_pool(mix);
    if success {
        host.push_encoder(mix);
    } else {
        host.free_pool(mix);
    }

    host.unlock_encoders(mix);
    host.leave_graphics();

    if success {
        host.raise_textures(mix);
    }
    host.unlock_lifecycle(mix);
    if !success {
        host.unpin(mix);
    }
    success
}

/// `stop_gpu_encode()`.
pub fn stop<H: GpuEncode>(host: &mut H) {
    let mix = host.mix();

    host.lock_lifecycle(mix);
    if host.tearing_down(mix) {
        // A concurrent stop already removed the last encoder and owns the
        // teardown.
        host.unlock_lifecycle(mix);
        return;
    }

    host.lock_encoders(mix);
    host.erase_encoder(mix);
    let last = host.encoder_count(mix) == 0;
    if last {
        host.set_tearing_down(mix, true);
    } else {
        // Keep the pool, and the pin on the mix, until this wait is over
        // (#7093).
        host.add_waiter(mix);
    }
    host.lower_textures(mix);
    host.unlock_encoders(mix);
    // Keep starts out while draining, but never hold the lifecycle mutex
    // across the worker wait.
    host.unlock_lifecycle(mix);

    host.wait_inactive(mix);

    if !last {
        host.lock_lifecycle(mix);
        if host.remove_waiter(mix) && !host.wake_starts(mix) {
            host.log_wake_failed();
        }
        host.unlock_lifecycle(mix);
        host.unpin(mix);
        return;
    }

    {
        // No stop may still be about to wait on the pool's event.
        host.lock_lifecycle(mix);
        while host.has_waiters(mix) {
            if !host.wait_teardown(mix) {
                host.log_wait_failed();
                break;
            }
        }
        host.unlock_lifecycle(mix);

        host.stop_pool_thread(mix);

        host.enter_graphics();
        host.lock_encoders(mix);
        host.free_pool(mix);
        host.unlock_encoders(mix);
        host.leave_graphics();

        host.lock_lifecycle(mix);
        host.set_tearing_down(mix, false);
        if !host.wake_starts(mix) {
            host.log_wake_failed();
        }
        host.unlock_lifecycle(mix);
        // Keep obs_reset_video() out through the last lifecycle-mutex use.
        host.unpin(mix);
    }
}
