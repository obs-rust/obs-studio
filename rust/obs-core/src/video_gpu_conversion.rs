//! Safe core of `libobs/obs-video-gpu-conversion.c.h`: the GPU conversion
//! and texture setup of a video mix.
//!
//! `obs_init_video_mix()` calls the three in order: [`init_gpu_conversion`]
//! creates the convert textures for the output format, [`init_gpu_copy_surfaces`]
//! the copy surfaces of one texture slot, and [`init_textures`] both plus the
//! render and output textures.
//!
//! The plan they read is [`crate::video_plan::output_plan`] (#6445): the
//! conversion techniques and texel sizes, the size and format of each plane,
//! and the render format and color space. All the C mutations — the mix
//! fields, the graphics calls and the `blog` lines — are the caller's
//! [`Host`], so nothing here keeps state, takes a lock or calls into libobs.
//!
//! The C's control flow is kept as it is, quirks included:
//!
//! - The no-conversion path logs the format, clears `gpu_conversion` and both
//!   texture flags, logs `NV12 texture support not available` (never P010) and
//!   returns true without touching a texture.
//! - The encode pair is created before the plane textures and its failure
//!   returns false at once, with no cleanup: the six convert slots have
//!   already been nulled.
//! - The plane loop keeps going after a failed plane, so every plane that can
//!   be created is; a failure then destroys and nulls both convert arrays
//!   whole, not only the planes that were attempted.
//! - [`init_gpu_copy_surfaces`] stops at the first failed plane and leaves the
//!   ones already created for the caller's cleanup; the `GS_UNKNOWN` planes
//!   are skipped without a surface.
//! - [`init_textures`] still creates the render and output textures after the
//!   slot loop failed, and only then cleans up every live copy surface of both
//!   arrays plus the two textures. `render_space` is set on success only.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

use obs_media_io::video_io::VideoFormat;

use crate::video_plan::{GsColorFormat, GsColorSpace, NUM_CHANNELS, OutputPlan};

/// `NUM_TEXTURES` of `obs-internal.h`: the texture slots of a mix.
pub const NUM_TEXTURES: usize = 2;

/// The `blog` lines the three helpers write, with the C's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Log {
    /// `GPU conversion not available for format: %u`, with the raw
    /// `video_format` value.
    GpuFormatUnavailable(u32),
    /// `NV12 texture support enabled`
    Nv12Enabled,
    /// `NV12 texture support not available`
    Nv12Unavailable,
    /// `P010 texture support enabled`
    P010Enabled,
    /// `P010 texture support not available`
    P010Unavailable,
}

/// Which `gs_texture_create_nv12` / `gs_texture_create_p010` pair the encode
/// textures come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeKind {
    Nv12,
    P010,
}

/// The mix the helpers read and write, and the graphics calls they make.
///
/// `GpuConversion` is `video->gpu_conversion`, which [`init_textures`] reads
/// per slot: [`init_gpu_conversion`] sets it on the no-conversion path only.
pub trait Host {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn base_width(&self) -> u32;
    fn base_height(&self) -> u32;
    fn format(&self) -> VideoFormat;
    /// The raw `info->format`, which the no-conversion line logs.
    fn format_value(&self) -> u32;
    /// `video_mix_plan(video_output_get_info(video->video))`.
    fn plan(&self) -> OutputPlan;

    fn nv12_available(&self) -> bool;
    fn p010_available(&self) -> bool;

    fn set_conversion(
        &self,
        needed: bool,
        techs: [Option<&'static CStr>; NUM_CHANNELS],
        width_i: f32,
        height_i: f32,
    );
    fn set_nv12_tex(&self, on: bool);
    fn set_p010_tex(&self, on: bool);
    fn set_gpu_conversion(&self, on: bool);
    fn gpu_conversion(&self) -> bool;
    fn set_render_space(&self, space: GsColorSpace);
    fn log(&self, line: Log);

    /// `convert_textures[0..3] = NULL; convert_textures_encode[0..3] = NULL`.
    fn clear_convert_slots(&self);
    fn create_encode_pair(&self, kind: EncodeKind, width: u32, height: u32) -> bool;
    fn create_convert_texture(
        &self,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool;
    /// Destroys and nulls every live slot of both convert arrays.
    fn destroy_all_convert_textures(&self);

    fn init_encode_copy_surface(&self, width: u32, height: u32, i: usize) -> bool;
    fn create_copy_surface(
        &self,
        i: usize,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool;
    /// Destroys and nulls every live copy surface of both arrays.
    fn destroy_all_copy_surfaces(&self);

    fn create_render_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool;
    fn create_output_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool;
    fn destroy_render_and_output(&self);
}

/// `obs_init_gpu_conversion`: copy the plan into the mix and create the
/// convert textures the output format needs.
pub fn init_gpu_conversion<H: Host>(host: &H) -> bool {
    let plan = host.plan();

    host.set_conversion(
        plan.conversion_needed,
        plan.conversion_techs,
        plan.conversion_width_i,
        plan.conversion_height_i,
    );

    let format = host.format();
    let nv12 = format == VideoFormat::Nv12 && host.nv12_available();
    let p010 = format == VideoFormat::P010 && host.p010_available();
    host.set_nv12_tex(nv12);
    host.set_p010_tex(p010);

    if !plan.conversion_needed {
        host.log(Log::GpuFormatUnavailable(host.format_value()));
        host.set_gpu_conversion(false);
        host.set_nv12_tex(false);
        host.set_p010_tex(false);
        host.log(Log::Nv12Unavailable);
        return true;
    }

    host.log(if nv12 {
        Log::Nv12Enabled
    } else {
        Log::Nv12Unavailable
    });
    host.log(if p010 {
        Log::P010Enabled
    } else {
        Log::P010Unavailable
    });

    host.clear_convert_slots();
    if nv12 {
        if !host.create_encode_pair(EncodeKind::Nv12, host.width(), host.height()) {
            return false;
        }
    } else if p010 && !host.create_encode_pair(EncodeKind::P010, host.width(), host.height()) {
        return false;
    }

    let mut success = true;
    for (channel, plane) in plan.planes.iter().enumerate() {
        if plane.format == GsColorFormat::Unknown {
            continue;
        }
        if !host.create_convert_texture(channel, plane.width, plane.height, plane.format) {
            success = false;
        }
    }

    if !success {
        host.destroy_all_convert_textures();
    }

    success
}

/// `obs_init_gpu_copy_surfaces`: the copy surface of every plane of slot `i`.
pub fn init_gpu_copy_surfaces<H: Host>(host: &H, i: usize) -> bool {
    let plan = host.plan();

    for (channel, plane) in plan.planes.iter().enumerate() {
        if plane.format == GsColorFormat::Unknown {
            continue;
        }
        if !host.create_copy_surface(i, channel, plane.width, plane.height, plane.format) {
            return false;
        }
    }

    true
}

/// `obs_init_textures`: the copy surfaces of every slot, then the render and
/// output textures.
pub fn init_textures<H: Host>(host: &H) -> bool {
    let plan = host.plan();
    let mut success = true;

    for i in 0..NUM_TEXTURES {
        if !host.init_encode_copy_surface(host.width(), host.height(), i) {
            success = false;
            break;
        }

        if host.gpu_conversion() {
            if !init_gpu_copy_surfaces(host, i) {
                success = false;
                break;
            }
        } else if !host.create_copy_surface(i, 0, host.width(), host.height(), plan.texture_format)
        {
            success = false;
            break;
        }
    }

    if !host.create_render_texture(host.base_width(), host.base_height(), plan.texture_format) {
        success = false;
    }
    if !host.create_output_texture(host.width(), host.height(), plan.texture_format) {
        success = false;
    }

    if success {
        host.set_render_space(plan.render_space);
    } else {
        host.destroy_all_copy_surfaces();
        host.destroy_render_and_output();
    }

    success
}
