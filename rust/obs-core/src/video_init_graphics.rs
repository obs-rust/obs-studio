//! `obs_init_graphics()`, from `libobs/obs-video-init-graphics.c.h`: the
//! graphics context and the resources libobs makes once with it.
//!
//! The steps are the original's order: `obs_init_graphics` is profiled, the
//! graphics device is created from the caller's `struct obs_video_info` (and a
//! failed creation ends that profile and maps the `GS_*` code, with nothing
//! else done), the GPU memory hook and the two video levels are stored, the
//! shader-compilation profile starts, the context is entered, the default
//! effect and the other base effects are loaded (the default-rectangle one
//! only when `gs_get_device_type()` is OpenGL), the point sampler and the
//! 2x2 RGBA transparent texture are created, and the required resources are
//! checked in the original's order (a second, independent OpenGL check gates
//! the default-rectangle slot). The context is then always left, both
//! profiles are ended and `OBS_VIDEO_SUCCESS` or `OBS_VIDEO_FAIL` is returned.
//! Nothing created before a missing required resource is freed or rolled back.
//!
//! [`Host`] is the seam: every method is one step of the original, in the
//! order the original took it, and every field, the graphics calls, the file
//! lookup and free, profiling and the `gpu_memory_hook` stay C.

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

use core::ffi::CStr;

use crate::video_plan::GsColorFormat;

/// `GS_SUCCESS`: `gs_create()` made the graphics device.
pub const GS_SUCCESS: i32 = 0;
/// `GS_ERROR_MODULE_NOT_FOUND`: `gs_create()` could not find the module.
pub const GS_ERROR_MODULE_NOT_FOUND: i32 = -2;
/// `GS_ERROR_NOT_SUPPORTED`: `gs_create()` did not support the request.
pub const GS_ERROR_NOT_SUPPORTED: i32 = -3;
/// `GS_DEVICE_OPENGL`: the graphics device is OpenGL.
pub const GS_DEVICE_OPENGL: i32 = 1;

/// `OBS_VIDEO_SUCCESS`.
pub const OBS_VIDEO_SUCCESS: i32 = 0;
/// `OBS_VIDEO_FAIL`.
pub const OBS_VIDEO_FAIL: i32 = -1;
/// `OBS_VIDEO_NOT_SUPPORTED`.
pub const OBS_VIDEO_NOT_SUPPORTED: i32 = -2;
/// `OBS_VIDEO_MODULE_NOT_FOUND`.
pub const OBS_VIDEO_MODULE_NOT_FOUND: i32 = -5;

/// The profile name the original passes `profile_start()` / `profile_end()`.
const OBS_INIT_GRAPHICS_NAME: &CStr = c"obs_init_graphics";
/// The profile name for the effect, sampler and texture creation.
const SHADER_COMP_NAME: &CStr = c"shader compilation";

/// The levels the original stores until `obs_set_video_levels()` is called.
const SDR_WHITE_LEVEL: f32 = 300.0;
const HDR_NOMINAL_PEAK_LEVEL: f32 = 1000.0;

/// The effect files the original loads, in its order.
const DEFAULT_EFFECT_FILE: &CStr = c"default.effect";
/// Loaded only when the first device-type query answers OpenGL.
const DEFAULT_RECT_EFFECT_FILE: &CStr = c"default_rect.effect";
const OPAQUE_EFFECT_FILE: &CStr = c"opaque.effect";
const SOLID_EFFECT_FILE: &CStr = c"solid.effect";
const REPEAT_EFFECT_FILE: &CStr = c"repeat.effect";
const CONVERSION_EFFECT_FILE: &CStr = c"format_conversion.effect";
const BICUBIC_EFFECT_FILE: &CStr = c"bicubic_scale.effect";
const LANCZOS_EFFECT_FILE: &CStr = c"lanczos_scale.effect";
const AREA_EFFECT_FILE: &CStr = c"area.effect";
const BILINEAR_LOWRES_EFFECT_FILE: &CStr = c"bilinear_lowres_scale.effect";
const PREMULTIPLIED_ALPHA_EFFECT_FILE: &CStr = c"premultiplied_alpha.effect";

/// `gs_sampler_info` fields the original leaves zero except for the
/// anisotropy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointSampler {
    /// `filter` (`GS_FILTER_POINT` is 0).
    pub filter: i32,
    /// `address_u`.
    pub address_u: i32,
    /// `address_v`.
    pub address_v: i32,
    /// `address_w`.
    pub address_w: i32,
    /// `max_anisotropy`, set to 1 by the original.
    pub max_anisotropy: i32,
    /// `border_color`.
    pub border_color: u32,
}

/// The effect slots of `struct obs_core_video`, in the original's load order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// `default_effect`.
    Default = 0,
    /// `default_rect_effect`, loaded only on OpenGL.
    DefaultRect = 1,
    /// `opaque_effect`.
    Opaque = 2,
    /// `solid_effect`.
    Solid = 3,
    /// `repeat_effect` (loaded, not checked for success).
    Repeat = 4,
    /// `conversion_effect`.
    Conversion = 5,
    /// `bicubic_effect` (loaded, not checked for success).
    Bicubic = 6,
    /// `lanczos_effect` (loaded, not checked for success).
    Lanczos = 7,
    /// `area_effect` (loaded, not checked for success).
    Area = 8,
    /// `bilinear_lowres_effect` (loaded, not checked for success).
    BilinearLowres = 9,
    /// `premultiplied_alpha_effect`.
    PremultipliedAlpha = 10,
}

/// The core's video state and the caller's video info: one method per step of
/// the original, in the order it took them.
pub trait Host {
    /// A `struct obs_video_info *`, the caller's.
    type Ovi: Copy;
    /// A `char *` returned by `obs_find_data_file()`, maybe NULL.
    type Name: Copy;
    /// A `gs_effect_t *`.
    type Effect: Copy;
    /// A `gs_samplerstate_t *`.
    type Sampler: Copy;
    /// A `gs_texture_t *`.
    type Texture: Copy;

    /// `profile_start(obs_init_graphics_name)`.
    fn profile_start(&mut self, name: &'static CStr);
    /// `gs_create(&video->graphics, ovi->graphics_module, ovi->adapter)`;
    /// the `GS_*` code it returned.
    fn create_graphics(&mut self, ovi: Self::Ovi) -> i32;
    /// `profile_end(obs_init_graphics_name)`.
    fn profile_end(&mut self, name: &'static CStr);

    /// `video->graphics->memory_hook = &gpu_memory_hook`.
    fn store_memory_hook(&mut self);
    /// `video->sdr_white_level = 300.f`.
    fn store_sdr_white_level(&mut self, level: f32);
    /// `video->hdr_nominal_peak_level = 1000.f`.
    fn store_hdr_nominal_peak_level(&mut self, level: f32);

    /// `gs_enter_context(video->graphics)`.
    fn enter_context(&mut self);

    /// `obs_find_data_file(file)`.
    fn find_data_file(&mut self, file: &'static CStr) -> Self::Name;
    /// `gs_effect_create_from_file(filename, NULL)`; `None` for NULL.
    fn create_effect_from_file(&mut self, filename: Self::Name) -> Option<Self::Effect>;
    /// `video-><slot> = effect`.
    fn store_effect(&mut self, which: Effect, effect: Option<Self::Effect>);
    /// `bfree(filename)`.
    fn free_file(&mut self, filename: Self::Name);

    /// `gs_get_device_type()`.
    fn device_type(&mut self) -> i32;

    /// `gs_samplerstate_create(&point_sampler)`; `None` for NULL.
    fn create_point_sampler(&mut self, info: &PointSampler) -> Option<Self::Sampler>;
    /// `video->point_sampler = sampler`.
    fn store_point_sampler(&mut self, sampler: Option<Self::Sampler>);
    /// `gs_texture_create(width, height, format, levels, &transparent_tex,
    /// flags)`; `None` for NULL.
    fn create_transparent_texture(
        &mut self,
        width: u32,
        height: u32,
        format: GsColorFormat,
        levels: u32,
        data: &[u8; 16],
        flags: u32,
    ) -> Option<Self::Texture>;
    /// `obs->video.transparent_texture = texture`.
    fn store_transparent_texture(&mut self, texture: Option<Self::Texture>);

    /// One read of the effect slot `which`.
    fn effect(&mut self, which: Effect) -> Option<Self::Effect>;
    /// One read of `video->point_sampler`.
    fn point_sampler(&mut self) -> Option<Self::Sampler>;
    /// One read of `video->transparent_texture`.
    fn transparent_texture(&mut self) -> Option<Self::Texture>;

    /// `gs_leave_context()`.
    fn leave_context(&mut self);
}

/// `obs_init_graphics()`: the graphics resources initialized in the original's
/// order, returning the `OBS_VIDEO_*` code.
pub fn init_graphics<H: Host>(host: &mut H, ovi: H::Ovi) -> i32 {
    host.profile_start(OBS_INIT_GRAPHICS_NAME);

    let errorcode = host.create_graphics(ovi);
    if errorcode != GS_SUCCESS {
        host.profile_end(OBS_INIT_GRAPHICS_NAME);

        return match errorcode {
            GS_ERROR_MODULE_NOT_FOUND => OBS_VIDEO_MODULE_NOT_FOUND,
            GS_ERROR_NOT_SUPPORTED => OBS_VIDEO_NOT_SUPPORTED,
            _ => OBS_VIDEO_FAIL,
        };
    }

    host.store_memory_hook();
    host.store_sdr_white_level(SDR_WHITE_LEVEL);
    host.store_hdr_nominal_peak_level(HDR_NOMINAL_PEAK_LEVEL);

    host.profile_start(SHADER_COMP_NAME);
    host.enter_context();

    load_effect(host, Effect::Default, DEFAULT_EFFECT_FILE);
    if host.device_type() == GS_DEVICE_OPENGL {
        load_effect(host, Effect::DefaultRect, DEFAULT_RECT_EFFECT_FILE);
    }
    load_effect(host, Effect::Opaque, OPAQUE_EFFECT_FILE);
    load_effect(host, Effect::Solid, SOLID_EFFECT_FILE);
    load_effect(host, Effect::Repeat, REPEAT_EFFECT_FILE);
    load_effect(host, Effect::Conversion, CONVERSION_EFFECT_FILE);
    load_effect(host, Effect::Bicubic, BICUBIC_EFFECT_FILE);
    load_effect(host, Effect::Lanczos, LANCZOS_EFFECT_FILE);
    load_effect(host, Effect::Area, AREA_EFFECT_FILE);
    load_effect(host, Effect::BilinearLowres, BILINEAR_LOWRES_EFFECT_FILE);
    load_effect(
        host,
        Effect::PremultipliedAlpha,
        PREMULTIPLIED_ALPHA_EFFECT_FILE,
    );

    let sampler = PointSampler {
        filter: 0,
        address_u: 0,
        address_v: 0,
        address_w: 0,
        max_anisotropy: 1,
        border_color: 0,
    };
    let sampler = host.create_point_sampler(&sampler);
    host.store_point_sampler(sampler);

    let transparent_tex_data = [0u8; 16];
    let texture =
        host.create_transparent_texture(2, 2, GsColorFormat::Rgba, 1, &transparent_tex_data, 0);
    host.store_transparent_texture(texture);

    let mut success = true;
    if host.effect(Effect::Default).is_none() {
        success = false;
    }
    if host.device_type() == GS_DEVICE_OPENGL && host.effect(Effect::DefaultRect).is_none() {
        success = false;
    }
    if host.effect(Effect::Opaque).is_none() {
        success = false;
    }
    if host.effect(Effect::Solid).is_none() {
        success = false;
    }
    if host.effect(Effect::Conversion).is_none() {
        success = false;
    }
    if host.effect(Effect::PremultipliedAlpha).is_none() {
        success = false;
    }
    if host.transparent_texture().is_none() {
        success = false;
    }
    if host.point_sampler().is_none() {
        success = false;
    }

    host.leave_context();
    host.profile_end(SHADER_COMP_NAME);
    host.profile_end(OBS_INIT_GRAPHICS_NAME);

    if success {
        OBS_VIDEO_SUCCESS
    } else {
        OBS_VIDEO_FAIL
    }
}

/// One effect: find its data file, create the effect from it, store it in
/// `which` and free the found name, in the original's order.
fn load_effect<H: Host>(host: &mut H, which: Effect, file: &'static CStr) {
    let filename = host.find_data_file(file);
    let effect = host.create_effect_from_file(filename);
    host.store_effect(which, effect);
    host.free_file(filename);
}
