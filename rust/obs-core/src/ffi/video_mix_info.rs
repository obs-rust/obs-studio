//! `make_video_info()` / `set_video_matrix()` (#6449). What they store is the
//! safe core's ([`crate::video_mix_info`]); the YUV parameters and format
//! queries are obs-media-io's and the inverse obs-graphics', called directly.
//! The mix's `color_matrix` stays C behind the private adapter of
//! `libobs/obs-video-mix-info-fields.c.h`, named through [`MixMatrix`] so
//! the Tier 3 probe can run the same shim body on its fixture mixes.
use core::ffi::{c_char, c_int, c_void};

pub use obs_media_io::ffi::video_io::video_output_info as OutputInfo;
use obs_media_io::video_io::{
    video_colorspace_from_c, video_format_from_c, video_range_type_from_c,
};

use crate::video_mix_info::{VideoSettings, color_matrix, video_info};

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;

/// `struct obs_video_info` from `libobs/obs.h`. The enums are `c_int`s.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct obs_video_info {
    pub graphics_module: *const c_char,
    pub fps_num: u32,
    pub fps_den: u32,
    pub base_width: u32,
    pub base_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub output_format: c_int,
    pub adapter: u32,
    pub gpu_conversion: bool,
    pub colorspace: c_int,
    pub range: c_int,
    pub scale_type: c_int,
}

/// The name `make_video_info()` gives every mix's video output.
pub static VIDEO_NAME: &core::ffi::CStr = c"video";

unsafe extern "C" {
    fn obs_video_mix_info_color_matrix(video: *mut Mix) -> *mut f32;
}

/// Where `set_video_matrix()` stores the 16 floats.
pub trait MixMatrix {
    /// `video->color_matrix`.
    ///
    /// # Safety
    /// `video` is a live mix.
    unsafe fn color_matrix(&mut self, video: *mut Mix) -> *mut f32;
}

/// The real mix field.
pub struct Libobs;

impl MixMatrix for Libobs {
    unsafe fn color_matrix(&mut self, video: *mut Mix) -> *mut f32 {
        // SAFETY: forwarded from this function's contract.
        unsafe { obs_video_mix_info_color_matrix(video) }
    }
}

/// # Safety
/// `vi` is writable and `ovi` readable, as for the C function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn make_video_info(vi: *mut OutputInfo, ovi: *mut obs_video_info) {
    // SAFETY: the caller guarantees `ovi` is readable.
    let ovi = unsafe { &*ovi };
    let out = video_info(&VideoSettings {
        output_format: ovi.output_format,
        fps_num: ovi.fps_num,
        fps_den: ovi.fps_den,
        output_width: ovi.output_width,
        output_height: ovi.output_height,
        range: ovi.range,
        colorspace: ovi.colorspace,
    });
    // SAFETY: the caller guarantees `vi` is writable; only these fields are
    // stored, the rest keep the caller's values.
    let vi = unsafe { &mut *vi };
    vi.name = VIDEO_NAME.as_ptr();
    vi.format = out.format;
    vi.fps_num = out.fps_num;
    vi.fps_den = out.fps_den;
    vi.width = out.width;
    vi.height = out.height;
    vi.range = out.range;
    vi.colorspace = out.colorspace;
    vi.cache_size = out.cache_size;
}

/// `set_video_matrix()` over the given mix field.
///
/// # Safety
/// `video` is a live mix for `calls` and `info` is readable.
pub unsafe fn set_video_matrix_with<M: MixMatrix>(
    calls: &mut M,
    video: *mut Mix,
    info: *const OutputInfo,
) {
    // SAFETY: the caller guarantees `info` is readable.
    let info = unsafe { &*info };
    let matrix = color_matrix(
        video_format_from_c(info.format),
        video_colorspace_from_c(info.colorspace),
        video_range_type_from_c(info.range),
    );
    // SAFETY: the caller guarantees a live mix, whose color_matrix holds 16
    // floats.
    unsafe {
        let dst = calls.color_matrix(video);
        core::ptr::copy_nonoverlapping(matrix.as_ptr(), dst, matrix.len());
    }
}

/// # Safety
/// As for the C function: `video` a live mix and `info` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn set_video_matrix(video: *mut Mix, info: *mut OutputInfo) {
    // SAFETY: the caller's contract, passed through.
    unsafe { set_video_matrix_with(&mut Libobs, video, info) }
}
