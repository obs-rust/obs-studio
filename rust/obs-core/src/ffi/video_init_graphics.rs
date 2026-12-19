//! `obs_init_graphics()` (#7183) over the private adapters of
//! `libobs/obs-video-init-graphics-fields.c.h`: every field of
//! `struct obs_core_video`, `video->graphics->memory_hook`, the `gpu_memory_hook`
//! and the graphics calls stay C. The order, the error mapping, the device
//! gates and the success predicate are the safe core's
//! ([`crate::video_init_graphics`]).
//!
//! `obs_init_graphics()` had no `EXPORT` in `obs.c.h`, reached only from
//! inside libobs (the reset's adapter in `obs-video-reset-fields.c.h`), so the
//! shim stays hidden (`libobs/cmake/rust-hidden.d`).

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use crate::ffi::canvas_video_info_getter::VideoInfo;
use crate::ffi::gpu_owner::gpu_memory_hook;
use crate::video_init_graphics::{Effect, Host, PointSampler, init_graphics};
use crate::video_plan::GsColorFormat;
use obs_util::ffi::darray::bfree;

unsafe extern "C" {
    fn obs_video_init_graphics_video() -> *mut c_void;
    fn obs_video_init_graphics_graphics(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_graphics_slot(video: *mut c_void) -> *mut *mut c_void;
    fn obs_video_init_graphics_store_memory_hook(video: *mut c_void, hook: *const c_void);
    fn obs_video_init_graphics_store_sdr_white_level(video: *mut c_void, level: f32);
    fn obs_video_init_graphics_store_hdr_nominal_peak_level(video: *mut c_void, level: f32);

    fn obs_video_init_graphics_default_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_default_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_default_rect_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_default_rect_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_opaque_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_opaque_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_solid_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_solid_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_repeat_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_repeat_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_conversion_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_conversion_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_bicubic_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_bicubic_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_lanczos_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_lanczos_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_area_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_area_effect(video: *mut c_void, effect: *mut c_void);
    fn obs_video_init_graphics_bilinear_lowres_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_bilinear_lowres_effect(
        video: *mut c_void,
        effect: *mut c_void,
    );
    fn obs_video_init_graphics_premultiplied_alpha_effect(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_premultiplied_alpha_effect(
        video: *mut c_void,
        effect: *mut c_void,
    );

    fn obs_video_init_graphics_point_sampler(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_point_sampler(video: *mut c_void, sampler: *mut c_void);
    fn obs_video_init_graphics_transparent_texture(video: *const c_void) -> *mut c_void;
    fn obs_video_init_graphics_store_transparent_texture(video: *mut c_void, texture: *mut c_void);

    fn gs_create(pgraphics: *mut *mut c_void, module: *const c_char, adapter: u32) -> c_int;
    fn gs_enter_context(graphics: *mut c_void);
    fn gs_leave_context();
    fn gs_get_device_type() -> c_int;
    fn gs_effect_create_from_file(
        file: *const c_char,
        error_string: *mut *mut c_char,
    ) -> *mut c_void;
    fn gs_samplerstate_create(info: *const c_void) -> *mut c_void;
    fn gs_texture_create(
        width: u32,
        height: u32,
        color_format: c_int,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> *mut c_void;
}

/// `struct gs_sampler_info` (`graphics/graphics.h`), the C layout the
/// sampler constructor reads.
#[repr(C)]
#[allow(non_camel_case_types)]
struct gs_sampler_info {
    filter: c_int,
    address_u: c_int,
    address_v: c_int,
    address_w: c_int,
    max_anisotropy: c_int,
    border_color: u32,
}

/// The core's video state, read once as the original's local is.
struct Core {
    /// `&obs->video`.
    video: *mut c_void,
}

// SAFETY: each method is one step of the C original through its private
// adapter or the graphics call of that name; the selected graphics context is
// the core's, entered for the calls between `enter_context()` and
// `leave_context()`.
impl Host for Core {
    type Ovi = *mut c_void;
    type Name = *mut c_char;
    type Effect = *mut c_void;
    type Sampler = *mut c_void;
    type Texture = *mut c_void;

    fn profile_start(&mut self, name: &'static CStr) {
        // SAFETY: `name` is a static NUL-terminated profile name.
        unsafe { obs_util::ffi::profiler::profile_start(name.as_ptr()) };
    }

    fn create_graphics(&mut self, ovi: Self::Ovi) -> i32 {
        // SAFETY: the caller's live `struct obs_video_info`, read for the two
        // fields `gs_create()` takes; the core's own graphics slot is its out
        // pointer.
        let info = unsafe { &*ovi.cast::<VideoInfo>() };
        unsafe {
            gs_create(
                obs_video_init_graphics_graphics_slot(self.video),
                info.graphics_module,
                info.adapter,
            )
        }
    }

    fn profile_end(&mut self, name: &'static CStr) {
        // SAFETY: the same name `profile_start()` took.
        unsafe { obs_util::ffi::profiler::profile_end(name.as_ptr()) };
    }

    fn store_memory_hook(&mut self) {
        // SAFETY: the device `gs_create()` just made is the core's, and the
        // hook is the C's own `gpu_memory_hook` static.
        unsafe {
            obs_video_init_graphics_store_memory_hook(
                self.video,
                ptr::from_ref(&gpu_memory_hook).cast(),
            );
        }
    }

    fn store_sdr_white_level(&mut self, level: f32) {
        // SAFETY: one float of the core's video state.
        unsafe { obs_video_init_graphics_store_sdr_white_level(self.video, level) };
    }

    fn store_hdr_nominal_peak_level(&mut self, level: f32) {
        // SAFETY: one float of the core's video state.
        unsafe { obs_video_init_graphics_store_hdr_nominal_peak_level(self.video, level) };
    }

    fn enter_context(&mut self) {
        // SAFETY: the device `gs_create()` just made, read from the core.
        unsafe { gs_enter_context(obs_video_init_graphics_graphics(self.video)) };
    }

    fn find_data_file(&mut self, file: &'static CStr) -> Self::Name {
        // SAFETY: `file` is a static NUL-terminated name.
        unsafe { super::find_data_file::obs_find_data_file(file.as_ptr()) }
    }

    fn create_effect_from_file(&mut self, filename: Self::Name) -> Option<Self::Effect> {
        // SAFETY: `filename` is what the find step returned (maybe NULL), the
        // context is entered and the C passes no error string.
        let effect = unsafe { gs_effect_create_from_file(filename, ptr::null_mut()) };
        (!effect.is_null()).then_some(effect)
    }

    fn store_effect(&mut self, which: Effect, effect: Option<Self::Effect>) {
        let effect = effect.unwrap_or(ptr::null_mut());
        // SAFETY: the core's own slot for `which`, written as the original
        // assigns it (NULL included).
        unsafe {
            match which {
                Effect::Default => {
                    obs_video_init_graphics_store_default_effect(self.video, effect);
                }
                Effect::DefaultRect => {
                    obs_video_init_graphics_store_default_rect_effect(self.video, effect);
                }
                Effect::Opaque => {
                    obs_video_init_graphics_store_opaque_effect(self.video, effect);
                }
                Effect::Solid => {
                    obs_video_init_graphics_store_solid_effect(self.video, effect);
                }
                Effect::Repeat => {
                    obs_video_init_graphics_store_repeat_effect(self.video, effect);
                }
                Effect::Conversion => {
                    obs_video_init_graphics_store_conversion_effect(self.video, effect);
                }
                Effect::Bicubic => {
                    obs_video_init_graphics_store_bicubic_effect(self.video, effect);
                }
                Effect::Lanczos => {
                    obs_video_init_graphics_store_lanczos_effect(self.video, effect);
                }
                Effect::Area => {
                    obs_video_init_graphics_store_area_effect(self.video, effect);
                }
                Effect::BilinearLowres => {
                    obs_video_init_graphics_store_bilinear_lowres_effect(self.video, effect);
                }
                Effect::PremultipliedAlpha => {
                    obs_video_init_graphics_store_premultiplied_alpha_effect(self.video, effect);
                }
            }
        }
    }

    fn free_file(&mut self, filename: Self::Name) {
        // SAFETY: the pointer `obs_find_data_file()` returned, maybe NULL,
        // which `bfree()` accepts.
        unsafe { bfree(filename.cast()) };
    }

    fn device_type(&mut self) -> i32 {
        // SAFETY: queries the entered graphics context.
        unsafe { gs_get_device_type() }
    }

    fn create_point_sampler(&mut self, info: &PointSampler) -> Option<Self::Sampler> {
        let info = gs_sampler_info {
            filter: info.filter,
            address_u: info.address_u,
            address_v: info.address_v,
            address_w: info.address_w,
            max_anisotropy: info.max_anisotropy,
            border_color: info.border_color,
        };
        // SAFETY: the C layout value is live and the context is entered.
        let sampler = unsafe { gs_samplerstate_create(ptr::from_ref(&info).cast()) };
        (!sampler.is_null()).then_some(sampler)
    }

    fn store_point_sampler(&mut self, sampler: Option<Self::Sampler>) {
        // SAFETY: one pointer of the core's video state.
        unsafe {
            obs_video_init_graphics_store_point_sampler(
                self.video,
                sampler.unwrap_or(ptr::null_mut()),
            );
        }
    }

    fn create_transparent_texture(
        &mut self,
        width: u32,
        height: u32,
        format: GsColorFormat,
        levels: u32,
        data: &[u8; 16],
        flags: u32,
    ) -> Option<Self::Texture> {
        // SAFETY: the C's `transparent_tex` points at these 16 bytes, live for
        // the call, and the context is entered.
        let transparent_tex: *const u8 = data.as_ptr();
        let texture = unsafe {
            gs_texture_create(
                width,
                height,
                format.to_c(),
                levels,
                &raw const transparent_tex,
                flags,
            )
        };
        (!texture.is_null()).then_some(texture)
    }

    fn store_transparent_texture(&mut self, texture: Option<Self::Texture>) {
        // SAFETY: one pointer of the core's video state.
        unsafe {
            obs_video_init_graphics_store_transparent_texture(
                self.video,
                texture.unwrap_or(ptr::null_mut()),
            );
        }
    }

    fn effect(&mut self, which: Effect) -> Option<Self::Effect> {
        // SAFETY: the core's own slot for `which`, read as the predicate does.
        let effect = unsafe {
            match which {
                Effect::Default => obs_video_init_graphics_default_effect(self.video),
                Effect::DefaultRect => obs_video_init_graphics_default_rect_effect(self.video),
                Effect::Opaque => obs_video_init_graphics_opaque_effect(self.video),
                Effect::Solid => obs_video_init_graphics_solid_effect(self.video),
                Effect::Repeat => obs_video_init_graphics_repeat_effect(self.video),
                Effect::Conversion => obs_video_init_graphics_conversion_effect(self.video),
                Effect::Bicubic => obs_video_init_graphics_bicubic_effect(self.video),
                Effect::Lanczos => obs_video_init_graphics_lanczos_effect(self.video),
                Effect::Area => obs_video_init_graphics_area_effect(self.video),
                Effect::BilinearLowres => {
                    obs_video_init_graphics_bilinear_lowres_effect(self.video)
                }
                Effect::PremultipliedAlpha => {
                    obs_video_init_graphics_premultiplied_alpha_effect(self.video)
                }
            }
        };
        (!effect.is_null()).then_some(effect)
    }

    fn point_sampler(&mut self) -> Option<Self::Sampler> {
        // SAFETY: the core's own point-sampler slot.
        let sampler = unsafe { obs_video_init_graphics_point_sampler(self.video) };
        (!sampler.is_null()).then_some(sampler)
    }

    fn transparent_texture(&mut self) -> Option<Self::Texture> {
        // SAFETY: the core's own transparent-texture slot.
        let texture = unsafe { obs_video_init_graphics_transparent_texture(self.video) };
        (!texture.is_null()).then_some(texture)
    }

    fn leave_context(&mut self) {
        // SAFETY: the context `enter_context()` entered is still current.
        unsafe { gs_leave_context() };
    }
}

/// `obs_init_graphics()`: the graphics device and the base resources the core
/// keeps for its lifetime.
///
/// # Safety
/// `ovi` is a live, readable `struct obs_video_info`; the core is initialized
/// and this runs with no graphics context entered, as the original required.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_graphics(ovi: *mut c_void) -> c_int {
    // SAFETY: the core's video state, read once as the C's local does; the
    // core is initialized for the whole call.
    let mut core = Core {
        video: unsafe { obs_video_init_graphics_video() },
    };
    init_graphics(&mut core, ovi)
}
