//! Thin bridge: `obs.c.h` owns the mix, its `video_t` and the graphics
//! device. The decisions are [`crate::video_gpu_conversion`]; this module is
//! the `struct obs_core_video_mix *` plumbing and the graphics calls.
//!
//! The field adapters (`libobs/obs-video-gpu-conversion-fields.c.h`) hand out
//! the mix's slots; the graphics calls are the `graphics.h` exports and
//! `obs_host_init_encode_copy_surface()` (Windows adds the encode staging to
//! the host, elsewhere it is a no-op answering true). The plan is
//! [`crate::video_plan::output_plan`] itself — the same function behind the
//! C `obs_video_output_plan()` export (the `video_mix_plan()` inline), so the
//! mix and the reference file read one plan.
//!
//! Intentional difference from C, where C dereferences a null pointer: a null
//! mix or a null `video_output_get_info()` answer reads as no textures (the
//! info is zeroed and nothing is created) instead of faulting. Callers inside
//! `obs_init_video_mix()` never pass either.

use core::ffi::{c_char, c_int, c_void};
use core::ptr;

use obs_media_io::ffi::video_io::video_output_info;
use obs_media_io::video_io::{VideoFormat, video_colorspace_from_c, video_format_from_c};

use crate::video_gpu_conversion::{self, EncodeKind, Host, Log, NUM_TEXTURES};
use crate::video_plan::NUM_CHANNELS;
use crate::video_plan::{GsColorFormat, GsColorSpace, OutputPlan, output_plan};

/// `LOG_INFO` of `libobs/util/base.h`.
const LOG_INFO: c_int = 300;
/// `GS_RENDER_TARGET` of `graphics.h`.
const GS_RENDER_TARGET: u32 = 1 << 2;
/// `GS_SHARED_KM_TEX` of `graphics.h`.
const GS_SHARED_KM_TEX: u32 = 1 << 6;

unsafe extern "C" {
    fn video_output_get_info(video: *const c_void) -> *const video_output_info;

    fn gs_nv12_available() -> bool;
    fn gs_p010_available() -> bool;
    fn gs_texture_create(
        width: u32,
        height: u32,
        color_format: c_int,
        levels: u32,
        data: *const *const u8,
        flags: u32,
    ) -> *mut c_void;
    fn gs_texture_create_nv12(
        tex_a: *mut *mut c_void,
        tex_b: *mut *mut c_void,
        width: u32,
        height: u32,
        flags: u32,
    ) -> bool;
    fn gs_texture_create_p010(
        tex_a: *mut *mut c_void,
        tex_b: *mut *mut c_void,
        width: u32,
        height: u32,
        flags: u32,
    ) -> bool;
    fn gs_texture_destroy(tex: *mut c_void);
    fn gs_stagesurface_create(width: u32, height: u32, color_format: c_int) -> *mut c_void;
    fn gs_stagesurface_destroy(surf: *mut c_void);

    fn obs_host_init_encode_copy_surface(
        video: *mut c_void,
        width: usize,
        height: usize,
        i: usize,
    ) -> bool;

    fn blog(level: c_int, fmt: *const c_char, ...);

    fn obs_video_gpu_conversion_video(mix: *const c_void) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_ovi(mix: *const c_void) -> *const c_void;
    fn obs_video_gpu_conversion_set_conversion(
        mix: *mut c_void,
        needed: bool,
        techs: *const *const c_char,
        width_i: f32,
        height_i: f32,
    );
    fn obs_video_gpu_conversion_nv12_tex(mix: *mut c_void) -> *mut bool;
    fn obs_video_gpu_conversion_p010_tex(mix: *mut c_void) -> *mut bool;
    fn obs_video_gpu_conversion_gpu_conversion(mix: *mut c_void) -> *mut bool;
    fn obs_video_gpu_conversion_render_space(mix: *mut c_void) -> *mut c_int;
    fn obs_video_gpu_conversion_convert_textures(mix: *mut c_void) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_convert_textures_encode(mix: *mut c_void) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_render_texture_slot(mix: *mut c_void) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_output_texture_slot(mix: *mut c_void) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_copy_surfaces(mix: *mut c_void, i: usize) -> *mut *mut c_void;
    fn obs_video_gpu_conversion_copy_surfaces_encode(mix: *mut c_void) -> *mut *mut c_void;
}

/// The mix's `ovi` mirror, the one the canvas getter already keeps.
type ObsVideoInfo = super::canvas_video_info_getter::VideoInfo;

/// A mix field whose address the adapters hand out, read and written through
/// the pointer so this module never mirrors the mix layout.
struct Mix {
    mix: *mut c_void,
}

impl Mix {
    /// The `video_output_info` of the mix's `video_t`, or none.
    fn info(&self) -> Option<&video_output_info> {
        // SAFETY: the mix's `video` slot and the info pointer are live for the
        // duration of `obs_init_video_mix()`.
        unsafe {
            let video = *obs_video_gpu_conversion_video(self.mix);
            if video.is_null() {
                return None;
            }
            video_output_get_info(video).as_ref()
        }
    }

    fn ovi(&self) -> Option<&ObsVideoInfo> {
        // SAFETY: `obs_video_gpu_conversion_ovi` returns `&mix->ovi`.
        unsafe {
            obs_video_gpu_conversion_ovi(self.mix)
                .cast::<ObsVideoInfo>()
                .as_ref()
        }
    }

    /// `video_mix_plan(video_output_get_info(video->video))`. A value outside
    /// either enum is `None`, which is the C `default:` branch: no conversion,
    /// SDR format and space.
    fn plan_of(&self, info: &video_output_info) -> OutputPlan {
        output_plan(
            video_format_from_c(info.format),
            video_colorspace_from_c(info.colorspace),
            info.width,
            info.height,
        )
    }
}

impl Host for Mix {
    fn width(&self) -> u32 {
        self.info().map_or(0, |info| info.width)
    }

    fn height(&self) -> u32 {
        self.info().map_or(0, |info| info.height)
    }

    fn base_width(&self) -> u32 {
        self.ovi().map_or(0, |ovi| ovi.base_width)
    }

    fn base_height(&self) -> u32 {
        self.ovi().map_or(0, |ovi| ovi.base_height)
    }

    fn format(&self) -> VideoFormat {
        self.info()
            .and_then(|info| video_format_from_c(info.format))
            .unwrap_or(VideoFormat::None)
    }

    fn format_value(&self) -> u32 {
        self.info().map_or(0, |info| info.format as u32)
    }

    fn plan(&self) -> OutputPlan {
        match self.info() {
            Some(info) => self.plan_of(info),
            None => OutputPlan::ZERO,
        }
    }

    fn nv12_available(&self) -> bool {
        // SAFETY: the probe reads the graphics device, which is live here.
        unsafe { gs_nv12_available() }
    }

    fn p010_available(&self) -> bool {
        // SAFETY: as in `nv12_available`.
        unsafe { gs_p010_available() }
    }

    fn set_conversion(
        &self,
        needed: bool,
        techs: [Option<&'static core::ffi::CStr>; NUM_CHANNELS],
        width_i: f32,
        height_i: f32,
    ) {
        let mut techs_c: [*const c_char; NUM_CHANNELS] = [ptr::null(); NUM_CHANNELS];
        for (slot, tech) in techs_c.iter_mut().zip(techs) {
            *slot = tech.map_or(ptr::null(), core::ffi::CStr::as_ptr);
        }
        // SAFETY: the mix is live, and `techs_c` has `NUM_CHANNELS`
        // NUL-terminable pointers the adapter copies out one by one.
        unsafe {
            obs_video_gpu_conversion_set_conversion(
                self.mix,
                needed,
                techs_c.as_ptr(),
                width_i,
                height_i,
            )
        }
    }

    fn set_nv12_tex(&self, on: bool) {
        // SAFETY: the adapter returns the address of the mix's flag.
        unsafe { *obs_video_gpu_conversion_nv12_tex(self.mix) = on }
    }

    fn set_p010_tex(&self, on: bool) {
        // SAFETY: as in `set_nv12_tex`.
        unsafe { *obs_video_gpu_conversion_p010_tex(self.mix) = on }
    }

    fn set_gpu_conversion(&self, on: bool) {
        // SAFETY: as in `set_nv12_tex`.
        unsafe { *obs_video_gpu_conversion_gpu_conversion(self.mix) = on }
    }

    fn gpu_conversion(&self) -> bool {
        // SAFETY: the adapter returns the address of the mix's flag.
        unsafe { *obs_video_gpu_conversion_gpu_conversion(self.mix) }
    }

    fn set_render_space(&self, space: GsColorSpace) {
        // SAFETY: the adapter returns the address of the mix's color space.
        unsafe { *obs_video_gpu_conversion_render_space(self.mix) = space.to_c() }
    }

    fn log(&self, line: Log) {
        // SAFETY: `blog` takes a NUL-terminated format and the matching
        // arguments; every text here is a static literal.
        unsafe {
            match line {
                Log::GpuFormatUnavailable(format) => blog(
                    LOG_INFO,
                    c"GPU conversion not available for format: %u".as_ptr(),
                    format,
                ),
                Log::Nv12Enabled => blog(LOG_INFO, c"NV12 texture support enabled".as_ptr()),
                Log::Nv12Unavailable => {
                    blog(LOG_INFO, c"NV12 texture support not available".as_ptr())
                }
                Log::P010Enabled => blog(LOG_INFO, c"P010 texture support enabled".as_ptr()),
                Log::P010Unavailable => {
                    blog(LOG_INFO, c"P010 texture support not available".as_ptr())
                }
            }
        }
    }

    fn clear_convert_slots(&self) {
        // SAFETY: both adapters return the mix's arrays of `NUM_CHANNELS`
        // texture slots.
        unsafe {
            let convert = obs_video_gpu_conversion_convert_textures(self.mix);
            let encode = obs_video_gpu_conversion_convert_textures_encode(self.mix);
            for c in 0..NUM_CHANNELS {
                *convert.add(c) = ptr::null_mut();
                *encode.add(c) = ptr::null_mut();
            }
        }
    }

    fn create_encode_pair(&self, kind: EncodeKind, width: u32, height: u32) -> bool {
        // SAFETY: the encode array has `NUM_CHANNELS` slots and the creator
        // writes the first two; the flags are the C's.
        unsafe {
            let encode = obs_video_gpu_conversion_convert_textures_encode(self.mix);
            let flags = GS_RENDER_TARGET | GS_SHARED_KM_TEX;
            match kind {
                EncodeKind::Nv12 => {
                    gs_texture_create_nv12(encode, encode.add(1), width, height, flags)
                }
                EncodeKind::P010 => {
                    gs_texture_create_p010(encode, encode.add(1), width, height, flags)
                }
            }
        }
    }

    fn create_convert_texture(
        &self,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool {
        // SAFETY: `channel < NUM_CHANNELS` comes from the plan's iteration; the
        // create returns null on failure, which the C stores and checks.
        unsafe {
            let slot = obs_video_gpu_conversion_convert_textures(self.mix).add(channel);
            *slot = gs_texture_create(
                width,
                height,
                format.to_c(),
                1,
                ptr::null(),
                GS_RENDER_TARGET,
            );
            !(*slot).is_null()
        }
    }

    fn destroy_all_convert_textures(&self) {
        // SAFETY: destroys and nulls every live slot of both arrays, exactly
        // the C's cleanup loop.
        unsafe {
            let convert = obs_video_gpu_conversion_convert_textures(self.mix);
            let encode = obs_video_gpu_conversion_convert_textures_encode(self.mix);
            for c in 0..NUM_CHANNELS {
                let tex = *convert.add(c);
                if !tex.is_null() {
                    gs_texture_destroy(tex);
                    *convert.add(c) = ptr::null_mut();
                }
                let tex = *encode.add(c);
                if !tex.is_null() {
                    gs_texture_destroy(tex);
                    *encode.add(c) = ptr::null_mut();
                }
            }
        }
    }

    fn init_encode_copy_surface(&self, width: u32, height: u32, i: usize) -> bool {
        // SAFETY: `i < NUM_TEXTURES` comes from the slot loop.
        unsafe { obs_host_init_encode_copy_surface(self.mix, width as usize, height as usize, i) }
    }

    fn create_copy_surface(
        &self,
        i: usize,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool {
        // SAFETY: `i < NUM_TEXTURES` and `channel < NUM_CHANNELS` come from the
        // loops; the create returns null on failure.
        unsafe {
            let slot = obs_video_gpu_conversion_copy_surfaces(self.mix, i).add(channel);
            *slot = gs_stagesurface_create(width, height, format.to_c());
            !(*slot).is_null()
        }
    }

    fn destroy_all_copy_surfaces(&self) {
        // SAFETY: destroys and nulls every live slot of both arrays, as the
        // C's cleanup loop does.
        unsafe {
            let encode = obs_video_gpu_conversion_copy_surfaces_encode(self.mix);
            for i in 0..NUM_TEXTURES {
                let row = obs_video_gpu_conversion_copy_surfaces(self.mix, i);
                for c in 0..NUM_CHANNELS {
                    let surf = *row.add(c);
                    if !surf.is_null() {
                        gs_stagesurface_destroy(surf);
                        *row.add(c) = ptr::null_mut();
                    }
                }
                let surf = *encode.add(i);
                if !surf.is_null() {
                    gs_stagesurface_destroy(surf);
                    *encode.add(i) = ptr::null_mut();
                }
            }
        }
    }

    fn create_render_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool {
        // SAFETY: the adapter returns the address of the mix's texture slot.
        unsafe {
            let slot = obs_video_gpu_conversion_render_texture_slot(self.mix);
            *slot = gs_texture_create(
                width,
                height,
                format.to_c(),
                1,
                ptr::null(),
                GS_RENDER_TARGET,
            );
            !(*slot).is_null()
        }
    }

    fn create_output_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool {
        // SAFETY: as in `create_render_texture`.
        unsafe {
            let slot = obs_video_gpu_conversion_output_texture_slot(self.mix);
            *slot = gs_texture_create(
                width,
                height,
                format.to_c(),
                1,
                ptr::null(),
                GS_RENDER_TARGET,
            );
            !(*slot).is_null()
        }
    }

    fn destroy_render_and_output(&self) {
        // SAFETY: destroys and nulls the two textures when they are live.
        unsafe {
            let render = obs_video_gpu_conversion_render_texture_slot(self.mix);
            if !(*render).is_null() {
                gs_texture_destroy(*render);
                *render = ptr::null_mut();
            }
            let output = obs_video_gpu_conversion_output_texture_slot(self.mix);
            if !(*output).is_null() {
                gs_texture_destroy(*output);
                *output = ptr::null_mut();
            }
        }
    }
}

/// `obs_init_gpu_conversion`: what [`video_gpu_conversion::init_gpu_conversion`]
/// decides, on the mix's fields and the graphics device.
///
/// # Safety
///
/// `mix` is the live mix `obs_init_video_mix()` is setting up.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_gpu_conversion(mix: *mut c_void) -> bool {
    video_gpu_conversion::init_gpu_conversion(&Mix { mix })
}

/// `obs_init_gpu_copy_surfaces`: slot `i` of the mix's copy surfaces.
///
/// # Safety
///
/// `mix` is live and `i < NUM_TEXTURES`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_gpu_copy_surfaces(mix: *mut c_void, i: usize) -> bool {
    video_gpu_conversion::init_gpu_copy_surfaces(&Mix { mix }, i)
}

/// `obs_init_textures`: the copy surfaces of every slot, then the render and
/// output textures.
///
/// # Safety
///
/// `mix` is the live mix `obs_init_video_mix()` is setting up, after
/// `obs_init_gpu_conversion()`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_init_textures(mix: *mut c_void) -> bool {
    video_gpu_conversion::init_textures(&Mix { mix })
}
