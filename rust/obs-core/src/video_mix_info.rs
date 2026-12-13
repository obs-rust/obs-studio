//! Safe core of `libobs/obs-video-mix-info.c.h`: `make_video_info()` and
//! `set_video_matrix()` (#6449), which `obs_init_video_mix()` uses to fill a
//! mix's video output info and color matrix.
//!
//! - [`video_info`]: the output info's name is `"video"`, its format, fps,
//!   size, range and colorspace are the video info's output values and its
//!   cache size is 6. Every other field keeps the caller's value.
//! - [`color_matrix`]: for a YUV output format, the format's YUV matrix for
//!   the colorspace and range, inverted (left as it was when the inverse is
//!   rejected), with its first two rows (R and G) swapped; for any other
//!   format, the identity. Row-major, 16 floats.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use obs_graphics::matrix4::Matrix4;
use obs_graphics::state_stacks::identity;
use obs_graphics::vec4::Vec4;
use obs_media_io::video_io::{VideoColorspace, VideoFormat, VideoRangeType, format_is_yuv};
use obs_media_io::video_matrices::parameters_for_format;

/// The `struct obs_video_info` values `make_video_info()` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoSettings<F, C, R> {
    pub output_format: F,
    pub fps_num: u32,
    pub fps_den: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub range: R,
    pub colorspace: C,
}

/// The `struct video_output_info` fields `make_video_info()` writes, name
/// aside (always `"video"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputInfo<F, C, R> {
    pub format: F,
    pub fps_num: u32,
    pub fps_den: u32,
    pub width: u32,
    pub height: u32,
    pub range: R,
    pub colorspace: C,
    pub cache_size: usize,
}

/// The cache size `make_video_info()` gives every mix's video output.
pub const CACHE_SIZE: usize = 6;

/// The output info `make_video_info()` writes for `settings`.
pub fn video_info<F, C, R>(settings: &VideoSettings<F, C, R>) -> OutputInfo<F, C, R>
where
    F: Copy,
    C: Copy,
    R: Copy,
{
    OutputInfo {
        format: settings.output_format,
        fps_num: settings.fps_num,
        fps_den: settings.fps_den,
        width: settings.output_width,
        height: settings.output_height,
        range: settings.range,
        colorspace: settings.colorspace,
        cache_size: CACHE_SIZE,
    }
}

/// The 16 floats `set_video_matrix()` stores for an output of `format`,
/// `colorspace` and `range`. An unknown format is not YUV; an unknown range
/// reads as partial, as `video_format_get_parameters_for_format()` does.
/// `colorspace` is `None` only outside the contract (the C inverts an
/// uninitialized matrix); the answer is then all zeros.
pub fn color_matrix(
    format: Option<VideoFormat>,
    colorspace: Option<VideoColorspace>,
    range: Option<VideoRangeType>,
) -> [f32; 16] {
    let format = format.unwrap_or(VideoFormat::None);
    if !format_is_yuv(format) {
        return flat(identity());
    }
    let Some(colorspace) = colorspace else {
        return [0.0; 16];
    };
    let range = range.unwrap_or(VideoRangeType::Partial);
    let params = rows(&parameters_for_format(colorspace, range, format).matrix);
    // matrix4_inv() leaves the matrix as it was when it rejects the inverse.
    let mut mat = params.try_inv().unwrap_or(params);
    // Swap R and G.
    core::mem::swap(&mut mat.x, &mut mat.y);
    flat(mat)
}

fn rows(m: &[f32; 16]) -> Matrix4 {
    let row = |i: usize| {
        let at = |j: usize| {
            m.get(i.saturating_mul(4).saturating_add(j))
                .copied()
                .unwrap_or(0.0)
        };
        Vec4::new(at(0), at(1), at(2), at(3))
    };
    Matrix4::new(row(0), row(1), row(2), row(3))
}

fn flat(m: Matrix4) -> [f32; 16] {
    let Matrix4 { x, y, z, t } = m;
    [
        x.x, x.y, x.z, x.w, y.x, y.y, y.z, y.w, z.x, z.y, z.z, z.w, t.x, t.y, t.z, t.w,
    ]
}
