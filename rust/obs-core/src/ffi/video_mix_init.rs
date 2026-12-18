//! `obs_create_video_mix()` (#7097) over the private adapters of
//! `libobs/obs-video-mix-init-fields.c.h`: every field, the mix lock, the
//! graphics context, the mutex and condition-variable calls, the release
//! builds and the seven log lines stay C. The order, the gates and the unwind
//! labels are the safe core's ([`crate::video_mix_init`]).
//!
//! `obs_create_video_mix()` had no `EXPORT` in `obs-internal.h`, reached only
//! from inside libobs, so the shim stays hidden (`libobs/cmake/rust-hidden.d`).
//! The local `struct video_output_info` that `make_video_info()` fills lives
//! here: the matrix and the video output open read that same struct.

use core::ffi::{c_int, c_void};
use core::ptr;

use crate::ffi::video_gpu_conversion::{obs_init_gpu_conversion, obs_init_textures};
use crate::ffi::video_mix_info::{
    Libobs, OutputInfo, make_video_info, obs_video_info, set_video_matrix_with,
};
use crate::video_mix_init::{Host, create_video_mix};

/// The core and the caller's info, plus the local `struct video_output_info`
/// `make_video_info()` fills and the two steps after it read.
struct Seam {
    vi: OutputInfo,
}

impl Seam {
    fn new() -> Self {
        Self {
            vi: OutputInfo {
                name: ptr::null(),
                format: 0,
                fps_num: 0,
                fps_den: 0,
                width: 0,
                height: 0,
                cache_size: 0,
                colorspace: 0,
                range: 0,
            },
        }
    }
}

unsafe extern "C" {
    fn obs_video_mix_init_mark_gpu_encoder_mutex(mix: *mut c_void);
    fn obs_video_mix_init_mark_gpu_encoder_lifecycle_mutex(mix: *mut c_void);
    fn obs_video_mix_init_copy_ovi(mix: *mut c_void, ovi: *const obs_video_info);
    fn obs_video_mix_init_share_main_fps(mix: *mut c_void);
    fn obs_video_mix_init_set_gpu_conversion(mix: *mut c_void, ovi: *const obs_video_info) -> bool;
    fn obs_video_mix_init_clear_activity(mix: *mut c_void);
    fn obs_video_mix_init_open_video_output(mix: *mut c_void, info: *mut OutputInfo) -> c_int;
    fn obs_video_mix_init_gpu_encoder_mutex_init(mix: *mut c_void) -> bool;
    fn obs_video_mix_init_gpu_encoder_lifecycle_mutex_init(mix: *mut c_void) -> bool;
    fn obs_video_mix_init_gpu_encoder_teardown_cond_init(mix: *mut c_void) -> bool;
    fn obs_video_mix_init_destroy_gpu_encoder_teardown_cond(mix: *mut c_void);
    fn obs_video_mix_init_destroy_gpu_encoder_lifecycle_mutex(mix: *mut c_void);
    fn obs_video_mix_init_destroy_gpu_encoder_mutex(mix: *mut c_void);
    fn obs_video_mix_init_log_invalid_video_parameters();
    fn obs_video_mix_init_log_video_output_open_failed();
    fn obs_video_mix_init_log_gpu_encoder_mutex_failed();
    fn obs_video_mix_init_log_gpu_encoder_lifecycle_mutex_failed();
    fn obs_video_mix_init_log_gpu_encoder_teardown_cond_failed();
    fn obs_video_mix_init_log_gpu_conversion_textures_failed();
    fn obs_video_mix_init_log_video_mix_textures_failed();
    fn obs_video_mix_init_alloc_mix() -> *mut c_void;

    fn obs_video_free_mixes_lock();
    fn obs_video_free_mixes_unlock();
    fn obs_video_free_mixes_count() -> usize;
    fn obs_video_free_mix_render_textures(mix: *mut c_void);
    fn obs_video_free_mix_close_video(mix: *mut c_void);
    fn obs_video_free_mix_free(mix: *mut c_void);
    fn obs_video_free_graphics_enter();
    fn obs_video_free_graphics_leave();
    fn obs_gpu_encode_set_tearing_down(mix: *mut c_void, tearing_down: bool);
}

impl Host for Seam {
    type Mix = *mut c_void;
    type Ovi = *mut c_void;

    fn mark_gpu_encoder_mutex(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_mark_gpu_encoder_mutex(mix) };
    }
    fn mark_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_mark_gpu_encoder_lifecycle_mutex(mix) };
    }

    fn make_video_info(&mut self, ovi: Self::Ovi) {
        let ovi = ovi.cast::<obs_video_info>();
        // SAFETY: `ovi` is the caller's readable `struct obs_video_info` and
        // `self.vi` is writable.
        unsafe { make_video_info(ptr::from_mut(&mut self.vi), ovi) };
    }
    fn copy_ovi(&mut self, mix: Self::Mix, ovi: Self::Ovi) {
        let ovi = ovi.cast::<obs_video_info>().cast_const();
        // SAFETY: `mix` is the live mix being initialized and `ovi` is the
        // caller's readable `struct obs_video_info`.
        unsafe { obs_video_mix_init_copy_ovi(mix, ovi) };
    }

    fn lock_mixes(&mut self) {
        // SAFETY: the core's mix lock, taken for the two reads below.
        unsafe { obs_video_free_mixes_lock() };
    }
    fn mix_count(&mut self) -> usize {
        // SAFETY: the mix lock `lock_mixes()` took.
        unsafe { obs_video_free_mixes_count() }
    }
    fn share_main_fps(&mut self, mix: Self::Mix) {
        // SAFETY: the mix lock `lock_mixes()` took and `mix` is the live mix
        // being initialized.
        unsafe { obs_video_mix_init_share_main_fps(mix) };
    }
    fn unlock_mixes(&mut self) {
        // SAFETY: the mix lock `lock_mixes()` took.
        unsafe { obs_video_free_mixes_unlock() };
    }

    fn set_gpu_conversion(&mut self, mix: Self::Mix, ovi: Self::Ovi) -> bool {
        let ovi = ovi.cast::<obs_video_info>().cast_const();
        // SAFETY: `mix` is the live mix being initialized and `ovi` is the
        // caller's readable `struct obs_video_info`.
        unsafe { obs_video_mix_init_set_gpu_conversion(mix, ovi) }
    }
    fn clear_activity(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_clear_activity(mix) };
    }
    fn set_video_matrix(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized and `self.vi` is the
        // info `make_video_info()` just wrote.
        unsafe { set_video_matrix_with(&mut Libobs, mix, &self.vi) };
    }
    fn open_video_output(&mut self, mix: Self::Mix) -> i32 {
        // SAFETY: `mix` is the live mix being initialized and `self.vi` is the
        // info `make_video_info()` wrote.
        unsafe { obs_video_mix_init_open_video_output(mix, ptr::from_mut(&mut self.vi)) }
    }

    fn init_gpu_encoder_mutex(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_gpu_encoder_mutex_init(mix) }
    }
    fn init_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_gpu_encoder_lifecycle_mutex_init(mix) }
    }
    fn init_gpu_encoder_teardown_cond(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_mix_init_gpu_encoder_teardown_cond_init(mix) }
    }
    fn clear_tearing_down(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_gpu_encode_set_tearing_down(mix, false) };
    }

    fn enter_graphics(&mut self) {
        // SAFETY: the core's graphics context, entered as the original did.
        unsafe { obs_video_free_graphics_enter() };
    }
    fn leave_graphics(&mut self) {
        // SAFETY: the graphics context `enter_graphics()` entered.
        unsafe { obs_video_free_graphics_leave() };
    }

    fn init_gpu_conversion(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_init_gpu_conversion(mix) }
    }
    fn init_textures(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_init_textures(mix) }
    }
    fn free_render_textures(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized.
        unsafe { obs_video_free_mix_render_textures(mix) };
    }

    fn destroy_gpu_encoder_teardown_cond(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized, whose condition
        // variable the teardown label destroys.
        unsafe { obs_video_mix_init_destroy_gpu_encoder_teardown_cond(mix) };
    }
    fn destroy_gpu_encoder_lifecycle_mutex(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized, whose lifecycle
        // mutex the teardown label destroys.
        unsafe { obs_video_mix_init_destroy_gpu_encoder_lifecycle_mutex(mix) };
    }
    fn destroy_gpu_encoder_mutex(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized, whose encoder mutex
        // the teardown label destroys.
        unsafe { obs_video_mix_init_destroy_gpu_encoder_mutex(mix) };
    }
    fn close_video_output(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the live mix being initialized, whose video output
        // the teardown label closes and clears.
        unsafe { obs_video_free_mix_close_video(mix) };
    }

    fn log_invalid_video_parameters(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_invalid_video_parameters() };
    }
    fn log_video_output_open_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_video_output_open_failed() };
    }
    fn log_gpu_encoder_mutex_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_gpu_encoder_mutex_failed() };
    }
    fn log_gpu_encoder_lifecycle_mutex_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_gpu_encoder_lifecycle_mutex_failed() };
    }
    fn log_gpu_encoder_teardown_cond_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_gpu_encoder_teardown_cond_failed() };
    }
    fn log_gpu_conversion_textures_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_gpu_conversion_textures_failed() };
    }
    fn log_video_mix_textures_failed(&mut self) {
        // SAFETY: the module's own log line.
        unsafe { obs_video_mix_init_log_video_mix_textures_failed() };
    }

    fn alloc_mix(&mut self) -> Self::Mix {
        // SAFETY: the allocator has no precondition.
        unsafe { obs_video_mix_init_alloc_mix() }
    }
    fn free_mix(&mut self, mix: Self::Mix) {
        // SAFETY: `mix` is the allocation `alloc_mix()` returned, which
        // `create_video_mix()` frees only after a failed initialization.
        unsafe { obs_video_free_mix_free(mix) };
    }
}

/// `obs_create_video_mix()`: the mix allocated, initialized and returned, or
/// NULL after freeing it when the initialization failed.
///
/// # Safety
/// `ovi` is the caller's live, readable `struct obs_video_info`; the core is
/// initialized and no lock the reset's are ordered behind is held.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_create_video_mix(ovi: *mut c_void) -> *mut c_void {
    let mut seam = Seam::new();
    match create_video_mix(&mut seam, ovi) {
        Some(mix) => mix,
        None => ptr::null_mut(),
    }
}
