//! `obs_init_video_mix()` and `obs_create_video_mix()`, from
//! `libobs/obs-video-mix-init.c.h`: a video mix's initialization.
//!
//! The mix is prepared in the original's order: the two GPU encoder mutexes
//! marked, the local `struct video_output_info` built from the caller's
//! `struct obs_video_info` and copied into the mix, the main canvas's frame
//! rate shared with the mix under the mix lock, the conversion flag stored,
//! the three activity flags cleared, the color matrix set, the video output
//! opened, the GPU encoder mutex, lifecycle mutex and teardown condition
//! variable initialized, the tearing-down flag cleared, and, inside the
//! graphics context, the GPU conversion textures (only when `gpu_conversion`
//! is set) and then the mix's textures created.
//!
//! `obs_init_video_mix()` returns `OBS_VIDEO_SUCCESS`, `OBS_VIDEO_INVALID_PARAM`
//! when the video output rejected its parameters (the output never opened, so
//! nothing is unwound), or `OBS_VIDEO_FAIL` after unwinding through the step
//! that failed: the initialized condition variable and mutexes destroyed and
//! marked, the video output closed and its pointer cleared. `obs_create_video_mix()`
//! allocates the mix zeroed, runs the initialization, and frees the mix and
//! returns `None` (the original's NULL) when it failed.
//!
//! [`Host`] is the seam: every method is one step of the original, in the
//! order the original took it, and every field, the graphics context, the
//! mutex and condition-variable calls, the release builds and the logs stay C.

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

/// `OBS_VIDEO_SUCCESS`.
pub const SUCCESS: i32 = 0;
/// `OBS_VIDEO_FAIL`.
pub const FAIL: i32 = -1;
/// `OBS_VIDEO_INVALID_PARAM`.
pub const INVALID_PARAM: i32 = -3;
/// `VIDEO_OUTPUT_SUCCESS`: `video_output_open()` opened the video.
pub const VIDEO_OUTPUT_SUCCESS: i32 = 0;
/// `VIDEO_OUTPUT_INVALIDPARAM`: `video_output_open()` rejected the parameters.
pub const VIDEO_OUTPUT_INVALIDPARAM: i32 = -1;

/// The core, the mix being initialized and the caller's `obs_video_info`: one
/// method per step of the original, in the order it took them.
pub trait Host {
    /// A `struct obs_core_video_mix *`, owned by the core.
    type Mix: Copy;

    /// A `struct obs_video_info *`, the caller's.
    type Ovi: Copy;

    /// `pthread_mutex_init_value(&video->gpu_encoder_mutex)`.
    fn mark_gpu_encoder_mutex(&mut self, mix: Self::Mix);
    /// `pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex)`.
    fn mark_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix);

    /// `make_video_info(&vi, ovi)`: the host fills its local
    /// `struct video_output_info` from the caller's info. The matrix and the
    /// open below read that same local.
    fn make_video_info(&mut self, ovi: Self::Ovi);
    /// `video->ovi = *ovi`.
    fn copy_ovi(&mut self, mix: Self::Mix, ovi: Self::Ovi);

    /// `pthread_mutex_lock(&obs->video.mixes_mutex)`.
    fn lock_mixes(&mut self);
    /// One read of `obs->video.mixes.num`.
    fn mix_count(&mut self) -> usize;
    /// Under the mix lock, when the count is nonzero: when
    /// `obs->data.main_canvas->mix` exists, its `ovi.fps_num` and
    /// `ovi.fps_den` are copied into `video->ovi`. Nothing without a main mix.
    fn share_main_fps(&mut self, mix: Self::Mix);
    /// `pthread_mutex_unlock(&obs->video.mixes_mutex)`.
    fn unlock_mixes(&mut self);

    /// `video->gpu_conversion = ovi->gpu_conversion`, returning the stored
    /// value: the flag the conversion step below is gated on.
    fn set_gpu_conversion(&mut self, mix: Self::Mix, ovi: Self::Ovi) -> bool;
    /// `video->gpu_was_active = false`, `raw_was_active = false` and
    /// `was_active = false`.
    fn clear_activity(&mut self, mix: Self::Mix);
    /// `set_video_matrix(video, &vi)` with the host's local `vi`.
    fn set_video_matrix(&mut self, mix: Self::Mix);
    /// `video_output_open(&video->video, &vi)` with the host's local `vi`;
    /// the `VIDEO_OUTPUT_*` code it returned.
    fn open_video_output(&mut self, mix: Self::Mix) -> i32;

    /// `pthread_mutex_init(&video->gpu_encoder_mutex, NULL) == 0`.
    fn init_gpu_encoder_mutex(&mut self, mix: Self::Mix) -> bool;
    /// `pthread_mutex_init(&video->gpu_encoder_lifecycle_mutex, NULL) == 0`.
    fn init_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix) -> bool;
    /// `pthread_cond_init(&video->gpu_encoder_teardown_cond, NULL) == 0`.
    fn init_gpu_encoder_teardown_cond(&mut self, mix: Self::Mix) -> bool;
    /// `video->gpu_encoder_tearing_down = false`.
    fn clear_tearing_down(&mut self, mix: Self::Mix);

    /// `gs_enter_context(obs->video.graphics)`.
    fn enter_graphics(&mut self);
    /// `gs_leave_context()`.
    fn leave_graphics(&mut self);

    /// `obs_init_gpu_conversion(video)`, called only when `gpu_conversion` is
    /// set.
    fn init_gpu_conversion(&mut self, mix: Self::Mix) -> bool;
    /// `obs_init_textures(video)`.
    fn init_textures(&mut self, mix: Self::Mix) -> bool;
    /// `obs_free_render_textures(video)`.
    fn free_render_textures(&mut self, mix: Self::Mix);

    /// `pthread_cond_destroy(&video->gpu_encoder_teardown_cond)`.
    fn destroy_gpu_encoder_teardown_cond(&mut self, mix: Self::Mix);
    /// `pthread_mutex_destroy(&video->gpu_encoder_lifecycle_mutex)`.
    fn destroy_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix);
    /// `pthread_mutex_destroy(&video->gpu_encoder_mutex)`.
    fn destroy_gpu_encoder_mutex(&mut self, mix: Self::Mix);
    /// `video_output_close(video->video)` and `video->video = NULL`.
    fn close_video_output(&mut self, mix: Self::Mix);

    /// `blog(LOG_ERROR, "Invalid video parameters specified")`.
    fn log_invalid_video_parameters(&mut self);
    /// `blog(LOG_ERROR, "Could not open video output")`.
    fn log_video_output_open_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not initialize GPU encoder mutex")`.
    fn log_gpu_encoder_mutex_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not initialize GPU encoder lifecycle mutex")`.
    fn log_gpu_encoder_lifecycle_mutex_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not initialize GPU encoder teardown condition
    /// variable")`.
    fn log_gpu_encoder_teardown_cond_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not initialize GPU video conversion textures")`.
    fn log_gpu_conversion_textures_failed(&mut self);
    /// `blog(LOG_ERROR, "Could not initialize video mix textures")`.
    fn log_video_mix_textures_failed(&mut self);

    /// `bzalloc(sizeof(struct obs_core_video_mix))`.
    fn alloc_mix(&mut self) -> Self::Mix;
    /// `bfree(video)`.
    fn free_mix(&mut self, mix: Self::Mix);
}

/// `obs_init_video_mix()`: the mix initialized in the original's order, and
/// the `OBS_VIDEO_*` code it returned.
pub fn init_video_mix<H: Host>(host: &mut H, ovi: H::Ovi, mix: H::Mix) -> i32 {
    host.mark_gpu_encoder_mutex(mix);
    host.mark_gpu_encoder_lifecycle_mutex(mix);

    host.make_video_info(ovi);
    host.copy_ovi(mix, ovi);

    host.lock_mixes();
    let mixes = host.mix_count();
    if mixes != 0 {
        host.share_main_fps(mix);
    }
    host.unlock_mixes();

    let gpu_conversion = host.set_gpu_conversion(mix, ovi);
    host.clear_activity(mix);
    host.set_video_matrix(mix);

    let errorcode = host.open_video_output(mix);
    if errorcode != VIDEO_OUTPUT_SUCCESS {
        if errorcode == VIDEO_OUTPUT_INVALIDPARAM {
            host.log_invalid_video_parameters();
            return INVALID_PARAM;
        }
        host.log_video_output_open_failed();
        return FAIL;
    }

    if !host.init_gpu_encoder_mutex(mix) {
        host.log_gpu_encoder_mutex_failed();
        fail_video_output(host, mix);
        return FAIL;
    }
    if !host.init_gpu_encoder_lifecycle_mutex(mix) {
        host.log_gpu_encoder_lifecycle_mutex_failed();
        fail_gpu_encoder_mutex(host, mix);
        return FAIL;
    }
    if !host.init_gpu_encoder_teardown_cond(mix) {
        host.log_gpu_encoder_teardown_cond_failed();
        fail_gpu_encoder_lifecycle_mutex(host, mix);
        return FAIL;
    }
    host.clear_tearing_down(mix);

    host.enter_graphics();
    if gpu_conversion && !host.init_gpu_conversion(mix) {
        host.leave_graphics();
        host.free_render_textures(mix);
        host.log_gpu_conversion_textures_failed();
        fail_gpu_encoder_teardown_cond(host, mix);
        return FAIL;
    }
    if !host.init_textures(mix) {
        host.leave_graphics();
        host.free_render_textures(mix);
        host.log_video_mix_textures_failed();
        fail_gpu_encoder_teardown_cond(host, mix);
        return FAIL;
    }

    host.leave_graphics();
    SUCCESS
}

/// `obs_create_video_mix()`: the mix allocated and initialized; `None` (the
/// original's NULL) after freeing it when the initialization failed.
pub fn create_video_mix<H: Host>(host: &mut H, ovi: H::Ovi) -> Option<H::Mix> {
    let mix = host.alloc_mix();
    if init_video_mix(host, ovi, mix) != SUCCESS {
        host.free_mix(mix);
        return None;
    }
    Some(mix)
}

/// `fail_gpu_encoder_teardown_cond`: the condition variable destroyed, then
/// the two mutexes and the video output unwound.
fn fail_gpu_encoder_teardown_cond<H: Host>(host: &mut H, mix: H::Mix) {
    host.destroy_gpu_encoder_teardown_cond(mix);
    fail_gpu_encoder_lifecycle_mutex(host, mix);
}

/// `fail_gpu_encoder_lifecycle_mutex`: the lifecycle mutex destroyed and
/// marked, then the encoder mutex and the video output unwound.
fn fail_gpu_encoder_lifecycle_mutex<H: Host>(host: &mut H, mix: H::Mix) {
    host.destroy_gpu_encoder_lifecycle_mutex(mix);
    host.mark_gpu_encoder_lifecycle_mutex(mix);
    fail_gpu_encoder_mutex(host, mix);
}

/// `fail_gpu_encoder_mutex`: the encoder mutex destroyed and marked, then the
/// video output closed.
fn fail_gpu_encoder_mutex<H: Host>(host: &mut H, mix: H::Mix) {
    host.destroy_gpu_encoder_mutex(mix);
    host.mark_gpu_encoder_mutex(mix);
    fail_video_output(host, mix);
}

/// `fail_video_output`: the video output closed and its pointer cleared.
fn fail_video_output<H: Host>(host: &mut H, mix: H::Mix) {
    host.close_video_output(mix);
}
