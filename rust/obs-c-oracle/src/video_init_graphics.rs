//! The oracle's fixture and steps for `libobs/obs-video-init-graphics.c.h`
//! (#7183): the original C and the Rust safe core of
//! `obs_core::video_init_graphics` on one fixture
//! (`oracle/video_init_graphics.c`).
use core::ffi::{c_char, c_void};

unsafe extern "C" {
    /// Arms the thread's fixture from `case` (a `struct vig_case`), keeping a
    /// previous one and starting a fresh effect log.
    pub fn oracle_vig_arm(case: *const c_void);
    /// Frees the thread's fixture.
    pub fn oracle_vig_free();
    /// Reads the video state (a `struct vig_state`).
    pub fn oracle_vig_state(out: *mut c_void);
    /// The effect log so far.
    pub fn oracle_vig_trace() -> *const c_char;
    /// Whether the effect log overflowed.
    pub fn oracle_vig_overflowed() -> bool;
    /// The fixture's caller `struct obs_video_info`.
    pub fn oracle_vig_info() -> *const c_void;
    /// `obs_init_graphics(&fixture's info)`, the original entry point.
    pub fn oracle_vig_init_c() -> i32;

    /// `gs_create(&video->graphics, ovi->graphics_module, ovi->adapter)`.
    pub fn oracle_vig_create_graphics(ovi: *const c_void) -> i32;
    /// `video->graphics->memory_hook = &gpu_memory_hook`.
    pub fn oracle_vig_set_memory_hook();
    /// `video->sdr_white_level = level`.
    pub fn oracle_vig_set_sdr_white_level(level: f32);
    /// `video->hdr_nominal_peak_level = level`.
    pub fn oracle_vig_set_hdr_nominal_peak_level(level: f32);
    /// `gs_enter_context(video->graphics)`.
    pub fn oracle_vig_enter_context();
    /// `gs_leave_context()`.
    pub fn oracle_vig_leave_context();
    /// `obs_find_data_file(file)`.
    pub fn oracle_vig_find_data_file(file: *const c_char) -> *mut c_char;
    /// `gs_effect_create_from_file(filename, NULL)`.
    pub fn oracle_vig_effect_create_from_file(filename: *const c_char) -> *mut c_void;
    /// `bfree(filename)`.
    pub fn oracle_vig_bfree(filename: *mut c_void);
    /// `profile_start(name)`.
    pub fn oracle_vig_profile_start(name: *const c_char);
    /// `profile_end(name)`.
    pub fn oracle_vig_profile_end(name: *const c_char);
    /// `gs_get_device_type()`.
    pub fn oracle_vig_device_type() -> i32;
    /// `gs_samplerstate_create(&info)` from the six scalar fields.
    pub fn oracle_vig_samplerstate_create(
        filter: i32,
        address_u: i32,
        address_v: i32,
        address_w: i32,
        max_anisotropy: i32,
        border_color: u32,
    ) -> *mut c_void;
    /// `gs_texture_create(width, height, format, levels, &data, flags)`.
    pub fn oracle_vig_texture_create(
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        data: *const u8,
        flags: u32,
    ) -> *mut c_void;
    /// Stores `effect` in the slot `which` (`Effect`'s discriminant).
    pub fn oracle_vig_store_effect(which: i32, effect: *mut c_void);
    /// Reads the effect slot `which` (`Effect`'s discriminant).
    pub fn oracle_vig_effect(which: i32) -> *mut c_void;
    /// `video->point_sampler = sampler`.
    pub fn oracle_vig_store_point_sampler(sampler: *mut c_void);
    /// `video->point_sampler`.
    pub fn oracle_vig_point_sampler() -> *mut c_void;
    /// `video->transparent_texture = texture`.
    pub fn oracle_vig_store_transparent_texture(texture: *mut c_void);
    /// `video->transparent_texture`.
    pub fn oracle_vig_transparent_texture() -> *mut c_void;
}
