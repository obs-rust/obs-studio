//! `obs_free_video_mix()`, `obs_free_video()` and `obs_free_graphics()`, from
//! `libobs/obs-video-free.c.h`: the video device's teardown.
//!
//! A mix is freed even when it never had a video: only the resource release is
//! gated. `obs_free_video()` walks the mix list under its mutex, re-reading the
//! length before each step, frees every entry and clears its slot, frees the
//! list, warns about the views that outlived their mixes, unlocks, and only then
//! releases the ready encoder groups and the task deque. `obs_free_graphics()`
//! does nothing without a device; with one it destroys the textures, the sampler
//! and the effects inside the context, leaves it, and destroys the device.
//!
//! [`Host`] is the seam: every method is one step of the original, in the order
//! the original took it, and every field it touches stays C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The core and the mix being freed, as the teardown sees them.
pub trait Host {
    /// A `struct obs_core_video_mix *`, owned by the core.
    type Mix: Copy + PartialEq;

    /// `video->video != NULL`.
    fn has_video(&mut self, mix: Self::Mix) -> bool;
    /// `video_output_close(video->video)` and the NULL write.
    fn close_video(&mut self, mix: Self::Mix);
    /// `obs_free_render_textures(video)`.
    fn free_render_textures(&mut self, mix: Self::Mix);
    /// Both deque frees and the `texture_rendered`/`textures_copied`/
    /// `texture_converted` reset.
    fn free_buffers(&mut self, mix: Self::Mix);
    /// The GPU encoder mutex and condition variable, the encoder list and the
    /// two counters.
    fn reset_encoder_state(&mut self, mix: Self::Mix);
    /// `bfree(video)`.
    fn free_mix(&mut self, mix: Self::Mix);

    /// `video->view != NULL`.
    fn has_view(&mut self, mix: Self::Mix) -> bool;

    fn lock_mixes(&mut self);
    fn unlock_mixes(&mut self);
    /// One read of `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;
    /// One read of `obs->video.mixes.array[index]`; an entry is never NULL (the
    /// original faulted on one), so `None` only skips a state C could not hold.
    fn mix_at(&mut self, index: usize) -> Option<Self::Mix>;
    /// `obs->video.mixes.array[index] = NULL`.
    fn clear_mix_slot(&mut self, index: usize);
    /// `da_free(obs->video.mixes)`.
    fn free_mix_list(&mut self);
    /// The "Number of remaining views" warning.
    fn log_remaining_views(&mut self, num_views: usize);

    /// One read of `obs->video.ready_encoder_groups.num`.
    fn ready_group_count(&mut self) -> usize;
    /// `obs_weak_encoder_release(list.array[index])`.
    fn release_ready_group(&mut self, index: usize);
    /// `da_free(obs->video.ready_encoder_groups)`.
    fn free_ready_groups(&mut self);
    /// `deque_free(&obs->video.tasks)`.
    fn free_tasks(&mut self);

    /// `obs->video.graphics != NULL`.
    fn graphics_present(&mut self) -> bool;
    fn enter_graphics(&mut self);
    /// `video->transparent_texture`.
    fn destroy_graphics_texture(&mut self);
    /// `video->point_sampler`.
    fn destroy_graphics_sampler(&mut self);
    /// The ten effects, and `default_effect = NULL`.
    fn destroy_graphics_effects(&mut self);
    fn leave_graphics(&mut self);
    /// `gs_destroy(video->graphics)` and the NULL write.
    fn destroy_graphics(&mut self);
}

/// `obs_free_video_mix()`: the resources released only when the mix opened a
/// video, then the mix itself, always.
pub fn free_video_mix<H: Host>(_host: &mut H, _mix: H::Mix) {
    todo!()
}

/// `obs_free_video()`: every mix freed and its slot cleared under the mix lock,
/// the list freed, the surviving views reported, then the ready encoder groups
/// and the task deque.
pub fn free_video<H: Host>(_host: &mut H) {
    todo!()
}

/// `obs_free_graphics()`: the device's own resources, only when there is a
/// device.
pub fn free_graphics<H: Host>(_host: &mut H) {
    todo!()
}
