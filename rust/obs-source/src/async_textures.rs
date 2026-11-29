//! Safe core of `libobs/obs-source-async-textures.c.h`: what
//! `obs_source_update_async_video()`, the deinterlace update,
//! `obs_source_set_video_frame_internal()` and
//! `obs_source_show_preloaded_video()` run to upload an async frame into the
//! source's textures, the hidden `update_async_textures()` and
//! `update_async_texture()` (declared in `obs-internal.h` without `EXPORT`),
//! and their steps.
//!
//! - [`update_async_textures`]: `async_flip` from the frame's flip and
//!   `async_linear_alpha` from its flags ([`async_upload::linear_alpha`]);
//!   through [`update_async_texrender`] when `async_gpu_conversion` is set
//!   and there is a texrender ([`async_upload::uses_texrender`]); else a
//!   frame of convert type none ([`async_upload::plain`]) sets the first
//!   texture's image from plane 0 (NULL included, as the C passes it) and
//!   returns true; else false.
//! - [`update_async_texture`]: the single-texture wrapper, the other planes
//!   NULL.
//! - [`update_async_texrender`]: the debug marker bracket; the texrender
//!   reset; [`upload_raw_frame`]; `async_width` and `async_height`; the
//!   conversion plan's technique ([`conversion_plan::technique`]) looked up
//!   in `obs->video.conversion_effect`; the plan's linear flag
//!   ([`conversion_plan::linear`]); the texrender begun at that size. When
//!   it begins: the framebuffer sRGB flag set to the linear flag (restored
//!   after), blending off (back on after), technique and pass 0 begun,
//!   `image` to `image3` set for each non-NULL texture, the six size
//!   uniforms ([`async_upload::size_uniforms`]), the HDR parameters
//!   (`obs->video.hdr_nominal_peak_level` clamped by
//!   [`async_upload::hlg_peak`], [`async_upload::maximum_nits`] of the
//!   frame's transfer over the SDR white level, the HLG exponent, the
//!   frame's `max_luminance` and `obs_get_video_hdr_nominal_peak_level()`),
//!   the three colour vectors from the frame's matrix, the range when the
//!   frame is limited ([`async_upload::sets_range`]), `gs_draw(GS_TRIS, 0,
//!   3)`, pass and technique ended, the texrender ended. Returns whether the
//!   texrender began.
//! - [`upload_raw_frame`]: for any convert type but none, each of the eight
//!   planes whose texture is set gets the frame's plane.
//!
//! Every decision is [`async_upload`] or [`conversion_plan`]. The source's
//! fields, the frame's planes and colour data, the effect, the HLG exponent
//! (`log10f()` in the C's float operations) and every graphics call stay C,
//! reached through the [`Host`] trait one access at a time, each where the C
//! made it.
//!
//! The C's two asserts (a convert type none frame reaching the texrender
//! upload, a full-range RGB frame asking for a technique) are compiled out
//! of the release builds (`NDEBUG`); this does what those builds do. No
//! intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// `MAX_AV_PLANES`: the planes of a frame and the source's textures.
pub const MAX_AV_PLANES: usize = 8;

/// `GS_TRIS` (`enum gs_draw_mode`).
pub const GS_TRIS: i32 = 3;

/// The conversion effect's params the upload sets, in the C's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Param {
    /// `"image"`.
    Image,
    /// `"image1"`.
    Image1,
    /// `"image2"`.
    Image2,
    /// `"image3"`.
    Image3,
    /// `"width"`.
    Width,
    /// `"height"`.
    Height,
    /// `"width_d2"`.
    WidthD2,
    /// `"height_d2"`.
    HeightD2,
    /// `"width_x2_i"`.
    WidthX2I,
    /// `"height_x2_i"`.
    HeightX2I,
    /// `"maximum_over_sdr_white_nits"`.
    MaximumOverSdrWhiteNits,
    /// `"hlg_exponent"`.
    HlgExponent,
    /// `"hdr_lw"`.
    HdrLw,
    /// `"hdr_lmax"`.
    HdrLmax,
    /// `"color_vec0"`.
    ColorVec0,
    /// `"color_vec1"`.
    ColorVec1,
    /// `"color_vec2"`.
    ColorVec2,
    /// `"color_range_min"`.
    ColorRangeMin,
    /// `"color_range_max"`.
    ColorRangeMax,
}

impl Param {
    /// The param's name in `format_conversion.effect`.
    pub const fn name(self) -> &'static CStr {
        match self {
            Param::Image => c"image",
            Param::Image1 => c"image1",
            Param::Image2 => c"image2",
            Param::Image3 => c"image3",
            Param::Width => c"width",
            Param::Height => c"height",
            Param::WidthD2 => c"width_d2",
            Param::HeightD2 => c"height_d2",
            Param::WidthX2I => c"width_x2_i",
            Param::HeightX2I => c"height_x2_i",
            Param::MaximumOverSdrWhiteNits => c"maximum_over_sdr_white_nits",
            Param::HlgExponent => c"hlg_exponent",
            Param::HdrLw => c"hdr_lw",
            Param::HdrLmax => c"hdr_lmax",
            Param::ColorVec0 => c"color_vec0",
            Param::ColorVec1 => c"color_vec1",
            Param::ColorVec2 => c"color_vec2",
            Param::ColorRangeMin => c"color_range_min",
            Param::ColorRangeMax => c"color_range_max",
        }
    }
}

/// The source's fields, the frame, the effect and the graphics calls the
/// upload makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A live, non-null frame.
    type Frame: Copy;
    /// The caller's `gs_texture_t *tex[MAX_AV_PLANES]`.
    type Textures: Copy;
    /// A non-null `gs_texture_t *`.
    type Texture: Copy;
    /// A non-null `gs_texrender_t *`.
    type Texrender: Copy;
    /// A `gs_effect_t *` as `obs->video.conversion_effect` holds it, NULL
    /// included.
    type Effect: Copy;
    /// A `gs_technique_t *` as the lookup gives it, NULL included.
    type Technique: Copy;
    /// A `gs_eparam_t *` as the lookup gives it, NULL included.
    type Param: Copy;

    /// `frame->flip`.
    fn frame_flip(&self, frame: Self::Frame) -> bool;
    /// `frame->flags`.
    fn frame_flags(&self, frame: Self::Frame) -> u8;
    /// `frame->format`, as `int`.
    fn frame_format(&self, frame: Self::Frame) -> i32;
    /// `frame->full_range`.
    fn frame_full_range(&self, frame: Self::Frame) -> bool;
    /// `frame->trc`.
    fn frame_trc(&self, frame: Self::Frame) -> u8;
    /// `frame->max_luminance`.
    fn frame_max_luminance(&self, frame: Self::Frame) -> u16;
    /// `frame->color_matrix[4 * row]` to `[4 * row + 3]`, as `vec4_set()`
    /// reads them.
    fn frame_color_row(&self, frame: Self::Frame, row: usize) -> [f32; 4];
    /// `source->async_flip = flip`.
    fn set_async_flip(&self, source: Self::Source, flip: bool);
    /// `source->async_linear_alpha = linear_alpha`.
    fn set_async_linear_alpha(&self, source: Self::Source, linear_alpha: bool);
    /// `source->async_gpu_conversion`.
    fn async_gpu_conversion(&self, source: Self::Source) -> bool;
    /// `source->async_width`.
    fn async_width(&self, source: Self::Source) -> u32;
    /// `source->async_height`.
    fn async_height(&self, source: Self::Source) -> u32;
    /// `tex[plane]`; `None` is NULL.
    fn texture(&self, textures: Self::Textures, plane: usize) -> Option<Self::Texture>;
    /// `gs_texture_set_image(tex, frame->data[plane],
    /// frame->linesize[plane], false)`; `None` is NULL.
    fn set_image(&self, tex: Option<Self::Texture>, frame: Self::Frame, plane: usize);
    /// `GS_DEBUG_MARKER_BEGIN(GS_DEBUG_COLOR_CONVERT_FORMAT, "Convert
    /// Format")`.
    fn marker_begin(&self);
    /// `GS_DEBUG_MARKER_END()`.
    fn marker_end(&self);
    /// `gs_texrender_reset(texrender)`.
    fn texrender_reset(&self, texrender: Self::Texrender);
    /// `obs->video.conversion_effect`.
    fn conversion_effect(&self) -> Self::Effect;
    /// `gs_effect_get_technique(effect, name)`; `None` is NULL.
    fn technique(&self, effect: Self::Effect, name: Option<&'static CStr>) -> Self::Technique;
    /// `gs_texrender_begin(texrender, cx, cy)`.
    fn texrender_begin(&self, texrender: Self::Texrender, cx: u32, cy: u32) -> bool;
    /// `gs_framebuffer_srgb_enabled()`.
    fn framebuffer_srgb_enabled(&self) -> bool;
    /// `gs_enable_framebuffer_srgb(enable)`.
    fn enable_framebuffer_srgb(&self, enable: bool);
    /// `gs_enable_blending(enable)`.
    fn enable_blending(&self, enable: bool);
    /// `gs_technique_begin(tech)` (the pass count is not looked at).
    fn technique_begin(&self, tech: Self::Technique);
    /// `gs_technique_begin_pass(tech, pass)` (the result is not looked
    /// at).
    fn technique_begin_pass(&self, tech: Self::Technique, pass: usize);
    /// `gs_effect_get_param_by_name(effect, param.name())`.
    fn param(&self, effect: Self::Effect, param: Param) -> Self::Param;
    /// `gs_effect_set_texture(param, tex)`.
    fn set_texture(&self, param: Self::Param, tex: Self::Texture);
    /// `gs_effect_set_float(param, value)`.
    fn set_float(&self, param: Self::Param, value: f32);
    /// `obs->video.hdr_nominal_peak_level`, read directly.
    fn hdr_nominal_peak_level_field(&self) -> f32;
    /// `obs_get_video_sdr_white_level()`.
    fn sdr_white_level(&self) -> f32;
    /// `0.2f + (0.42f * log10f(hlg_peak_level / 1000.f))`, in the C's
    /// float operations.
    fn hlg_exponent(&self, hlg_peak_level: f32) -> f32;
    /// `obs_get_video_hdr_nominal_peak_level()`.
    fn hdr_nominal_peak_level(&self) -> f32;
    /// `gs_effect_set_vec4(param, &vec)` of a `vec4_set()` of `value`.
    fn set_vec4(&self, param: Self::Param, value: [f32; 4]);
    /// `gs_effect_set_val(param, frame->color_range_min, sizeof(float) *
    /// 3)`.
    fn set_range_min(&self, param: Self::Param, frame: Self::Frame);
    /// `gs_effect_set_val(param, frame->color_range_max, sizeof(float) *
    /// 3)`.
    fn set_range_max(&self, param: Self::Param, frame: Self::Frame);
    /// `gs_draw(mode, start, count)`.
    fn draw(&self, mode: i32, start: u32, count: u32);
    /// `gs_technique_end_pass(tech)`.
    fn technique_end_pass(&self, tech: Self::Technique);
    /// `gs_technique_end(tech)`.
    fn technique_end(&self, tech: Self::Technique);
    /// `gs_texrender_end(texrender)`.
    fn texrender_end(&self, texrender: Self::Texrender);
}

/// `upload_raw_frame(tex, frame)`.
pub fn upload_raw_frame<H: Host>(host: &H, textures: H::Textures, frame: H::Frame) {
    let _ = (host, textures, frame);
    todo!("upload_raw_frame")
}

/// `update_async_texrender(source, frame, tex, texrender)`.
pub fn update_async_texrender<H: Host>(
    host: &H,
    source: H::Source,
    frame: H::Frame,
    textures: H::Textures,
    texrender: H::Texrender,
) -> bool {
    let _ = (host, source, frame, textures, texrender);
    todo!("update_async_texrender")
}

/// `update_async_textures(source, frame, tex, texrender)`; `None` is a
/// NULL texrender.
pub fn update_async_textures<H: Host>(
    host: &H,
    source: H::Source,
    frame: H::Frame,
    textures: H::Textures,
    texrender: Option<H::Texrender>,
) -> bool {
    let _ = (host, source, frame, textures, texrender);
    todo!("update_async_textures")
}

/// `update_async_texture(source, frame, tex, texrender)`: `textures` is the
/// caller's array of `tex` and seven NULLs.
pub fn update_async_texture<H: Host>(
    host: &H,
    source: H::Source,
    frame: H::Frame,
    textures: H::Textures,
    texrender: Option<H::Texrender>,
) -> bool {
    let _ = (host, source, frame, textures, texrender);
    todo!("update_async_texture")
}
