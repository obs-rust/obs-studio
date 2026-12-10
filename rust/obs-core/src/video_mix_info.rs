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
    // RED stub (#6449): only the enums are carried over.
    OutputInfo {
        format: settings.output_format,
        fps_num: 0,
        fps_den: 0,
        width: 0,
        height: 0,
        range: settings.range,
        colorspace: settings.colorspace,
        cache_size: 0,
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
    let _ = (format, colorspace, range, rows, parameters_for_format, format_is_yuv);
    [0.0; 16]
}

fn rows(m: &[f32; 16]) -> Matrix4 {
    let row = |i: usize| {
        let at = |j: usize| m.get(i.saturating_mul(4).saturating_add(j)).copied().unwrap_or(0.0);
        Vec4::new(at(0), at(1), at(2), at(3))
    };
    Matrix4::new(row(0), row(1), row(2), row(3))
}
