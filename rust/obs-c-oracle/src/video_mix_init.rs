//! The oracle's fixture and steps for `libobs/obs-video-mix-init.c.h` (#7097):
//! the original C and the Rust safe core of `obs_core::video_mix_init` on one
//! fixture (`oracle/video_mix_init.c`).
use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// Arms the thread's fixture from `case` (a `struct vmi_case`), keeping a
    /// previous one and starting a fresh effect log.
    pub fn oracle_vmi_arm(case: *const c_void);
    /// Frees the thread's fixture.
    pub fn oracle_vmi_free();
    /// Reads the mix's state (a `struct vmi_state`).
    pub fn oracle_vmi_state(out: *mut c_void);
    /// The effect log so far.
    pub fn oracle_vmi_trace() -> *const c_char;
    /// Whether the effect log overflowed.
    pub fn oracle_vmi_overflowed() -> bool;
    /// The fixture's caller `struct obs_video_info`.
    pub fn oracle_vmi_info() -> *const c_void;
    /// The fixture's `struct obs_core_video_mix`.
    pub fn oracle_vmi_mix_ptr() -> *mut c_void;
    /// `obs_create_video_mix(&fixture's info)`, the original entry point.
    pub fn oracle_vmi_create_c() -> *mut c_void;

    /// `pthread_mutex_init_value(&video->gpu_encoder_mutex)`.
    pub fn oracle_vmi_mark_encoder(mix: *mut c_void);
    /// `pthread_mutex_init_value(&video->gpu_encoder_lifecycle_mutex)`.
    pub fn oracle_vmi_mark_lifecycle(mix: *mut c_void);
    /// `make_video_info(&vi, ovi)` into the fixture's `vi`.
    pub fn oracle_vmi_make_video_info(ovi: *mut c_void);
    /// `video->ovi = *ovi`.
    pub fn oracle_vmi_copy_ovi(mix: *mut c_void, ovi: *mut c_void);
    /// `pthread_mutex_lock(&obs->video.mixes_mutex)`.
    pub fn oracle_vmi_lock_mixes();
    /// One read of `obs->video.mixes.num`.
    pub fn oracle_vmi_mix_count() -> usize;
    /// Under the mix lock: shares the main mix's frame rate when one exists.
    pub fn oracle_vmi_share_main_fps(mix: *mut c_void);
    /// `pthread_mutex_unlock(&obs->video.mixes_mutex)`.
    pub fn oracle_vmi_unlock_mixes();
    /// `video->gpu_conversion = ovi->gpu_conversion`.
    pub fn oracle_vmi_set_gpu_conversion(mix: *mut c_void, ovi: *mut c_void) -> bool;
    /// Clears the mix's three activity flags.
    pub fn oracle_vmi_clear_activity(mix: *mut c_void);
    /// `set_video_matrix(video, &vi)` with the fixture's `vi`.
    pub fn oracle_vmi_set_video_matrix(mix: *mut c_void);
    /// `video_output_open(&video->video, &vi)` with the fixture's `vi`.
    pub fn oracle_vmi_open_video_output(mix: *mut c_void) -> i32;
    /// `pthread_mutex_init(&video->gpu_encoder_mutex, NULL) == 0`.
    pub fn oracle_vmi_init_gpu_encoder_mutex(mix: *mut c_void) -> bool;
    /// `pthread_mutex_init(&video->gpu_encoder_lifecycle_mutex, NULL) == 0`.
    pub fn oracle_vmi_init_gpu_encoder_lifecycle_mutex(mix: *mut c_void) -> bool;
    /// `pthread_cond_init(&video->gpu_encoder_teardown_cond, NULL) == 0`.
    pub fn oracle_vmi_init_gpu_encoder_teardown_cond(mix: *mut c_void) -> bool;
    /// `video->gpu_encoder_tearing_down = false`.
    pub fn oracle_vmi_clear_tearing_down(mix: *mut c_void);
    /// `gs_enter_context(obs->video.graphics)`.
    pub fn oracle_vmi_enter_graphics();
    /// `gs_leave_context()`.
    pub fn oracle_vmi_leave_graphics();
    /// `obs_init_gpu_conversion(video)`.
    pub fn oracle_vmi_init_gpu_conversion(mix: *mut c_void) -> bool;
    /// `obs_init_textures(video)`.
    pub fn oracle_vmi_init_textures(mix: *mut c_void) -> bool;
    /// `obs_free_render_textures(video)`.
    pub fn oracle_vmi_free_render_textures(mix: *mut c_void);
    /// `pthread_cond_destroy(&video->gpu_encoder_teardown_cond)`.
    pub fn oracle_vmi_destroy_gpu_encoder_teardown_cond(mix: *mut c_void);
    /// `pthread_mutex_destroy(&video->gpu_encoder_lifecycle_mutex)`.
    pub fn oracle_vmi_destroy_gpu_encoder_lifecycle_mutex(mix: *mut c_void);
    /// `pthread_mutex_destroy(&video->gpu_encoder_mutex)`.
    pub fn oracle_vmi_destroy_gpu_encoder_mutex(mix: *mut c_void);
    /// `video_output_close(video->video)` and `video->video = NULL`.
    pub fn oracle_vmi_close_video_output(mix: *mut c_void);
    /// `blog(LOG_ERROR, ...)`: `which` picks one of the module's seven lines.
    pub fn oracle_vmi_log(which: i32);
    /// `bzalloc(sizeof(struct obs_core_video_mix))`.
    pub fn oracle_vmi_alloc_mix() -> *mut c_void;
    /// `bfree(video)`.
    pub fn oracle_vmi_free_mix(mix: *mut c_void);
}
