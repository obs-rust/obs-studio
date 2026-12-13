//! `obs_free_video_mix()`, `obs_free_video()` and `obs_free_graphics()` over the
//! private adapters of `libobs/obs-video-free-fields.c.h`: every field of
//! `struct obs_core_video_mix` and `struct obs_core_video` they touch stays C.
//! The gates and the order are the safe core's ([`crate::video_free`]).
//!
//! `obs_free_video_mix()` had no `EXPORT` and the other two were `static` in
//! `obs.c.h`, reached only from inside libobs, so the shims stay hidden
//! (`libobs/cmake/rust-hidden.d`).

use core::ffi::c_void;
use core::ptr::NonNull;

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;

unsafe extern "C" {
    fn obs_video_free_mix_has_video(video: *const Mix) -> bool;
    fn obs_video_free_mix_close_video(video: *mut Mix);
    fn obs_video_free_mix_render_textures(video: *mut Mix);
    fn obs_video_free_mix_free_buffers(video: *mut Mix);
    fn obs_video_free_mix_reset_encoder_state(video: *mut Mix);
    fn obs_video_free_mix_free(video: *mut Mix);

    fn obs_video_free_mix_has_view(video: *const Mix) -> bool;

    fn obs_video_free_mixes_lock();
    fn obs_video_free_mixes_unlock();
    fn obs_video_free_mixes_count() -> usize;
    fn obs_video_free_mixes_at(index: usize) -> *mut Mix;
    fn obs_video_free_mixes_clear(index: usize);
    fn obs_video_free_mixes_da_free();
    fn obs_video_free_log_remaining_views(num_views: usize);

    fn obs_video_free_ready_group_count() -> usize;
    fn obs_video_free_ready_group_release(index: usize);
    fn obs_video_free_ready_groups_free();
    fn obs_video_free_tasks();

    fn obs_video_free_graphics_present() -> bool;
    fn obs_video_free_graphics_enter();
    fn obs_video_free_graphics_destroy_texture();
    fn obs_video_free_graphics_destroy_sampler();
    fn obs_video_free_graphics_destroy_effects();
    fn obs_video_free_graphics_leave();
    fn obs_video_free_graphics_destroy();
}

/// The core's video state and the mixes it owns.
struct Core;

// SAFETY: each method is one step of the C original through its private
// adapter; the core is live for the whole call and the mixes are its own.
impl crate::video_free::Host for Core {
    type Mix = NonNull<Mix>;

    fn has_video(&mut self, mix: NonNull<Mix>) -> bool {
        // SAFETY: a mix the core owns and has not freed yet.
        unsafe { obs_video_free_mix_has_video(mix.as_ptr()) }
    }

    fn close_video(&mut self, mix: NonNull<Mix>) {
        // SAFETY: as in `has_video`; the mix still holds its video handle.
        unsafe { obs_video_free_mix_close_video(mix.as_ptr()) };
    }

    fn free_render_textures(&mut self, mix: NonNull<Mix>) {
        // SAFETY: as in `has_video`.
        unsafe { obs_video_free_mix_render_textures(mix.as_ptr()) };
    }

    fn free_buffers(&mut self, mix: NonNull<Mix>) {
        // SAFETY: as in `has_video`.
        unsafe { obs_video_free_mix_free_buffers(mix.as_ptr()) };
    }

    fn reset_encoder_state(&mut self, mix: NonNull<Mix>) {
        // SAFETY: as in `has_video`.
        unsafe { obs_video_free_mix_reset_encoder_state(mix.as_ptr()) };
    }

    fn free_mix(&mut self, mix: NonNull<Mix>) {
        // SAFETY: the mix being freed, released once, and not read afterwards.
        unsafe { obs_video_free_mix_free(mix.as_ptr()) };
    }

    fn has_view(&mut self, mix: NonNull<Mix>) -> bool {
        // SAFETY: as in `has_video`, before the mix is freed.
        unsafe { obs_video_free_mix_has_view(mix.as_ptr()) }
    }

    fn lock_mixes(&mut self) {
        // SAFETY: the live core's mixes_mutex, not held by this thread (the
        // core locks once and unlocks once).
        unsafe { obs_video_free_mixes_lock() };
    }

    fn unlock_mixes(&mut self) {
        // SAFETY: called once, after `lock_mixes`.
        unsafe { obs_video_free_mixes_unlock() };
    }

    fn mix_count(&mut self) -> usize {
        // SAFETY: read under mixes_mutex.
        unsafe { obs_video_free_mixes_count() }
    }

    fn mix_at(&mut self, index: usize) -> Option<NonNull<Mix>> {
        // SAFETY: `index < mix_count()` under the same hold of mixes_mutex.
        NonNull::new(unsafe { obs_video_free_mixes_at(index) })
    }

    fn clear_mix_slot(&mut self, index: usize) {
        // SAFETY: as in `mix_at`, after the entry's mix was freed.
        unsafe { obs_video_free_mixes_clear(index) };
    }

    fn free_mix_list(&mut self) {
        // SAFETY: the list is empty of live mixes; freed once, under the lock.
        unsafe { obs_video_free_mixes_da_free() };
    }

    fn log_remaining_views(&mut self, num_views: usize) {
        // SAFETY: the core's logger, called with a static format.
        unsafe { obs_video_free_log_remaining_views(num_views) };
    }

    fn ready_group_count(&mut self) -> usize {
        // SAFETY: after the mix unlock, as in C.
        unsafe { obs_video_free_ready_group_count() }
    }

    fn release_ready_group(&mut self, index: usize) {
        // SAFETY: `index < ready_group_count()`.
        unsafe { obs_video_free_ready_group_release(index) };
    }

    fn free_ready_groups(&mut self) {
        // SAFETY: every group was released; freed once.
        unsafe { obs_video_free_ready_groups_free() };
    }

    fn free_tasks(&mut self) {
        // SAFETY: the core's task deque, freed once with the video state.
        unsafe { obs_video_free_tasks() };
    }

    fn graphics_present(&mut self) -> bool {
        // SAFETY: reads the core's graphics handle.
        unsafe { obs_video_free_graphics_present() }
    }

    fn enter_graphics(&mut self) {
        // SAFETY: a present device, entered once.
        unsafe { obs_video_free_graphics_enter() };
    }

    fn destroy_graphics_texture(&mut self) {
        // SAFETY: inside the context just entered.
        unsafe { obs_video_free_graphics_destroy_texture() };
    }

    fn destroy_graphics_sampler(&mut self) {
        // SAFETY: inside the context just entered.
        unsafe { obs_video_free_graphics_destroy_sampler() };
    }

    fn destroy_graphics_effects(&mut self) {
        // SAFETY: inside the context just entered.
        unsafe { obs_video_free_graphics_destroy_effects() };
    }

    fn leave_graphics(&mut self) {
        // SAFETY: the context `enter_graphics` entered.
        unsafe { obs_video_free_graphics_leave() };
    }

    fn destroy_graphics(&mut self) {
        // SAFETY: after leaving the context; the handle is cleared with it.
        unsafe { obs_video_free_graphics_destroy() };
    }
}

/// `obs_free_video_mix()`: the resources released when the mix had a video, then
/// the mix itself.
///
/// # Safety
/// `video` is a mix the core owns and has not freed (NULL is outside the valid
/// domain and faults in C), freed once; its video handle, when it has one, is
/// live and stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_free_video_mix(video: *mut Mix) {
    let Some(mix) = NonNull::new(video) else {
        return;
    };
    crate::video_free::free_video_mix(&mut Core, mix);
}

/// `obs_free_video()`: every mix freed with its slot cleared under the mix lock,
/// then the ready encoder groups and the task deque.
///
/// # Safety
/// The core is live and not already freed; its `mixes_mutex` is not held by this
/// thread, and every listed mix was made by `obs_create_video_mix()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_free_video() {
    crate::video_free::free_video(&mut Core);
}

/// `obs_free_graphics()`: the device's resources destroyed inside its context,
/// then the device itself.
///
/// # Safety
/// The core is live; the graphics device, when present, is one `gs_create()`
/// made and is not entered by this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_free_graphics() {
    crate::video_free::free_graphics(&mut Core);
}
